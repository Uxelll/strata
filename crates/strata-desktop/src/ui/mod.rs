//! StrataOS Native GTK 4 Desktop Application — Minimalist Technical Workbench UI.
//!
//! Architecture:
//! - Minimal top header bar with live workspace breadcrumb, `Ctrl+K` Command Palette,
//!   manifest sync indicator, Simulation (Dry-Run) toggle, and async refresh.
//! - Persistent logically grouped sidebar (`232px`) with live status micro-badges and
//!   collapsible Operation Console Drawer toggle.
//! - Zero main-thread blocking: all potentially blocking operations (diagnostics, hardware
//!   preflight, theme toolkit sync, snapshots, password updates, privileged manifest writes,
//!   rebuilds, rollbacks, GC, and installation) run on background worker threads and update
//!   GTK widgets safely via polled channels.

mod pages_env;
mod pages_ops;
mod pages_state;
mod pages_system;

use crate::config::AppConfig;
use crate::doctor::{run_diagnostics, DiagnosticsReport};
use crate::gtk_ffi::*;
use crate::hardware::read_memory_telemetry;
use crate::installer::{run_preflight, InstallerWizardState, PreflightReport};
use crate::json::JsonValue;
use crate::lifecycle::{
    activate_closure, cancel_closure_preview, get_manifest_diff, get_system_status,
    ClosureBuildPreview, PendingState, ProgressEvent, SystemStatusReport,
};
use crate::packages::{
    build_search_nix_expr, compute_package_sync_for_config, search_nixpkgs,
    verify_declared_packages, PackageSearchHit, PackageVerifyInfo, VerifyStatus,
};
use crate::state::{list_packages, load_or_default_manifest, SaveOutcome, StateError};
use crate::theme::{current_theme_id, generate_gtk4_app_css, get_theme};
use crate::VERSION;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::os::raw::c_void;
use std::rc::Rc;
use std::sync::mpsc;

pub enum WorkerMsg {
    Progress(ProgressEvent),
    PreviewReady(ClosureBuildPreview),
    Finished { ok: bool, summary: String },
}

pub enum AsyncMsg {
    SaveDone {
        res: Result<SaveOutcome, StateError>,
        clear_entry: Option<usize>,
    },
    ActionDone {
        ok: bool,
        message: String,
        apply_palette: Option<String>,
        refresh_pages: bool,
        clear_entries: Vec<usize>,
    },
    DiagnosticsReady {
        report: DiagnosticsReport,
        status_msg: Option<String>,
        refresh_state: bool,
    },
    PreflightReady {
        report: PreflightReport,
        status_msg: Option<String>,
    },
    PackageSearchReady {
        seq: u64,
        query: String,
        result: Result<Vec<PackageSearchHit>, String>,
    },
    PackageVerifyReady {
        seq: u64,
        result: Result<Vec<PackageVerifyInfo>, String>,
    },
}

#[derive(Clone)]
pub struct UiContext {
    pub state: Rc<RefCell<AppState>>,
    pub refreshing: Rc<Cell<bool>>,
    pub alive: Rc<Cell<bool>>,
}

pub struct SetupFormWidgets {
    pub hostname: Widget,
    pub username: Widget,
    pub timezone: Widget,
    pub locale: Widget,
    pub kb_layout: Widget,
    pub kb_variant: Widget,
    pub kb_options: Widget,
    pub profile: Widget,
    pub palette: Widget,
    pub disk: Widget,
    pub encryption: Widget,
    pub smartd: Widget,
    pub tpm2_unlock: Widget,
    pub tmpfs_root: Widget,
    pub tmpfs_tmp: Widget,
    pub zram_pct: Widget,
    pub zram_max: Widget,
    pub kernel: Widget,
    pub virt: Widget,
    pub fwupd: Widget,
    pub thunderbolt: Widget,
    pub sensors: Widget,
    pub battery_limit: Widget,
    pub nvidia_open: Widget,
    pub gpu_intel: Widget,
    pub gpu_amd: Widget,
    pub gpu_nvidia: Widget,
    pub prime_intel: Widget,
    pub prime_amd: Widget,
    pub prime_nvidia: Widget,
    pub dns: Widget,
    pub dns_dot: Widget,
    pub dnssec: Widget,
    pub mdns: Widget,
    pub mac_rand: Widget,
    pub tailscale: Widget,
    pub tcp_bbr: Widget,
    pub mtu_probe: Widget,
    pub sqm_en: Widget,
    pub sqm_up: Widget,
    pub sqm_down: Widget,
    pub sqm_rtt: Widget,
    pub qos_en: Widget,
    pub qos_dscp: Widget,
    pub qos_prio: Widget,
    pub qos_ports: Widget,
    pub perf_tuning: Widget,
    pub perf_sched: Widget,
    pub shader_max: Widget,
    pub nix_daemon_iso: Widget,
    pub gamemode: Widget,
    pub thermald: Widget,
    pub irqbalance: Widget,
    pub oomd_limit: Widget,
}

pub struct InstallerFormWidgets {
    pub disk: Widget,
    pub target_root: Widget,
    pub hostname: Widget,
    pub username: Widget,
    pub pw1: Widget,
    pub pw2: Widget,
    pub pw_hash_lbl: Widget,
    pub profile: Widget,
    pub palette: Widget,
    pub encryption: Widget,
    pub use_login_pw_luks: Widget,
    pub luks_pw1: Widget,
    pub luks_pw2: Widget,
    pub locale: Widget,
    pub keyboard: Widget,
    pub timezone: Widget,
    pub dns: Widget,
}

pub struct NavEntry {
    pub id: String,
    pub title: String,
    pub group: String,
    pub keywords: String,
    pub btn: Widget,
    pub badge: Widget,
}

#[derive(Default)]
pub struct OverviewState {
    pub container: Widget,
}

#[derive(Default)]
pub struct LifecycleState {
    pub boot_chk: Widget,
    pub commit_chk: Widget,
    pub rebuild_chk: Widget,
    pub flake_box: Widget,
    pub gens_box: Widget,
    pub clean_mode_dd: Widget,
    pub clean_keep_spin: Widget,
    pub clean_since_entry: Widget,
    pub clean_opt_chk: Widget,
}

pub struct DiagnosticsState {
    pub summary_box: Widget,
    pub checks_box: Widget,
    pub drift_box: Widget,
    pub suggestions_box: Widget,
    pub filter: String,
    pub filter_btns: Vec<(String, Widget)>,
    pub last_report: Option<DiagnosticsReport>,
    pub loading: bool,
}

impl Default for DiagnosticsState {
    fn default() -> Self {
        Self {
            summary_box: Widget::NULL,
            checks_box: Widget::NULL,
            drift_box: Widget::NULL,
            suggestions_box: Widget::NULL,
            filter: "all".into(),
            filter_btns: Vec::new(),
            last_report: None,
            loading: false,
        }
    }
}

pub struct PackagesState {
    pub summary_box: Widget,
    pub rebuild_cta_btn: Widget,
    pub verify_btn: Widget,
    pub add_entry: Widget,
    pub nix_search_entry: Widget,
    pub nix_search_btn: Widget,
    pub nix_search_status_lbl: Widget,
    pub nix_search_sw: Widget,
    pub nix_search_results_box: Widget,
    pub bundle_tabs_box: Widget,
    pub bundle_meta_lbl: Widget,
    pub bundle_add_all_btn: Widget,
    pub bundle_chips_host: Widget,
    pub count_lbl: Widget,
    pub search_entry: Widget,
    pub status_filter_btns: Vec<(String, Widget)>,
    pub sort_btn: Widget,
    pub select_toggle_btn: Widget,
    pub remove_selected_btn: Widget,
    pub prune_builtins_btn: Widget,
    pub clear_all_btn: Widget,
    pub issues_banner_box: Widget,
    pub list_box: Widget,
    pub pending_rm_panel: Widget,
    pub pending_rm_box: Widget,
    pub builtin_host: Widget,
    pub active_category: String,
    pub status_filter: String,
    pub sort_asc: bool,
    pub selected: HashSet<String>,
    pub verify_cache: HashMap<String, PackageVerifyInfo>,
    pub verify_seq: u64,
    pub verify_loading: bool,
    pub search_seq: u64,
    pub search_loading: bool,
    pub last_search_query: String,
    pub last_search_hits: Vec<PackageSearchHit>,
    pub last_search_error: Option<String>,
}

impl Default for PackagesState {
    fn default() -> Self {
        Self {
            summary_box: Widget::NULL,
            rebuild_cta_btn: Widget::NULL,
            verify_btn: Widget::NULL,
            add_entry: Widget::NULL,
            nix_search_entry: Widget::NULL,
            nix_search_btn: Widget::NULL,
            nix_search_status_lbl: Widget::NULL,
            nix_search_sw: Widget::NULL,
            nix_search_results_box: Widget::NULL,
            bundle_tabs_box: Widget::NULL,
            bundle_meta_lbl: Widget::NULL,
            bundle_add_all_btn: Widget::NULL,
            bundle_chips_host: Widget::NULL,
            count_lbl: Widget::NULL,
            search_entry: Widget::NULL,
            status_filter_btns: Vec::new(),
            sort_btn: Widget::NULL,
            select_toggle_btn: Widget::NULL,
            remove_selected_btn: Widget::NULL,
            prune_builtins_btn: Widget::NULL,
            clear_all_btn: Widget::NULL,
            issues_banner_box: Widget::NULL,
            list_box: Widget::NULL,
            pending_rm_panel: Widget::NULL,
            pending_rm_box: Widget::NULL,
            builtin_host: Widget::NULL,
            active_category: "cli".into(),
            status_filter: "all".into(),
            sort_asc: true,
            selected: HashSet::new(),
            verify_cache: HashMap::new(),
            verify_seq: 0,
            verify_loading: false,
            search_seq: 0,
            search_loading: false,
            last_search_query: String::new(),
            last_search_hits: Vec::new(),
            last_search_error: None,
        }
    }
}

#[derive(Default)]
pub struct PersistenceState {
    pub preset_dd: Widget,
    pub preset_desc_lbl: Widget,
    pub scope_dd: Widget,
    pub kind_dd: Widget,
    pub path_entry: Widget,
    pub lists_box: Widget,
}

#[derive(Default)]
pub struct ProfilesState {
    pub profiles_box: Widget,
    pub features_box: Widget,
    pub perf_tuning_sw: Widget,
    pub perf_sched_dd: Widget,
    pub perf_shader_spin: Widget,
    pub perf_nix_iso_sw: Widget,
    pub perf_gamemode_sw: Widget,
    pub perf_thermald_sw: Widget,
    pub perf_irq_sw: Widget,
    pub perf_oomd_spin: Widget,
}

#[derive(Default)]
pub struct DisplayState {
    pub motion_dd: Widget,
    pub audio_dd: Widget,
    pub kde_connect_sw: Widget,
    pub night_light_sw: Widget,
    pub night_light_spin: Widget,
    pub out_entry: Widget,
    pub mode_entry: Widget,
    pub pos_entry: Widget,
    pub scale_entry: Widget,
    pub vrr_dd: Widget,
    pub rot_dd: Widget,
    pub list_box: Widget,
}

#[derive(Default)]
pub struct ThemesState {
    pub active_lbl: Widget,
    pub themes_box: Widget,
}

#[derive(Default)]
pub struct SecurityState {
    pub hardening_dd: Widget,
    pub fw_sw: Widget,
    pub tcp_ports_entry: Widget,
    pub udp_ports_entry: Widget,
    pub apparmor_sw: Widget,
    pub usbguard_sw: Widget,
    pub fido2_sw: Widget,
    pub ssh_sw: Widget,
    pub ssh_port_spin: Widget,
    pub pw_auth_sw: Widget,
    pub lockout_banner: Widget,
    pub new_key_entry: Widget,
    pub keys_box: Widget,
    pub pw_user_entry: Widget,
    pub pw1_entry: Widget,
    pub pw2_entry: Widget,
}

#[derive(Default)]
pub struct SnapshotsState {
    pub dir_lbl: Widget,
    pub label_entry: Widget,
    pub keep_spin: Widget,
    pub rec_enable_sw: Widget,
    pub rec_sched_dd: Widget,
    pub rec_ret_spin: Widget,
    pub rec_free_spin: Widget,
    pub restore_entry: Widget,
    pub restore_path_entry: Widget,
    pub restore_preview_lbl: Widget,
    pub list_box: Widget,
}

#[derive(Default)]
pub struct SettingsState {
    pub setup: Option<SetupFormWidgets>,
    pub raw_tv: Widget,
    pub cfg_rows_box: Widget,
}

#[derive(Default)]
pub struct InstallerState {
    pub preflight_box: Widget,
    pub disks_box: Widget,
    pub form: Option<InstallerFormWidgets>,
    pub pw_hash_cache: String,
    pub gpus_cache: Vec<String>,
    pub prime_cache: Option<JsonValue>,
    pub preseed_imported: bool,
    pub loading: bool,
}

pub struct ResponsiveBox {
    pub widget: Widget,
    pub breakpoint: i32,
    pub homogeneous_when_wide: bool,
    pub currently_vertical: bool,
}

pub struct AppState {
    pub cfg: AppConfig,
    pub initial_page: String,
    pub installer_mode: bool,
    pub active_page: String,
    pub dirty_pages: HashSet<String>,

    pub window: Widget,
    pub css_provider: *mut c_void,
    pub stack: Widget,
    pub sidebar_shell: Widget,
    pub nav_entries: Vec<NavEntry>,
    pub breadcrumb_page_lbl: Widget,
    pub sidebar_meta_lbl: Widget,
    pub sync_pill_btn: Widget,
    pub sync_pill_lbl: Widget,
    pub dry_pill: Widget,
    pub dry_run_sw: Widget,
    pub ram_telemetry_lbl: Widget,

    pub status_strip: Widget,
    pub status_strip_icon: Widget,
    pub status_strip_lbl: Widget,

    pub console_spinner: Widget,
    pub console_lbl: Widget,
    pub console_progress: Widget,
    pub console_log_tv: Widget,
    pub workspace_paned: Widget,
    pub console_panel: Widget,
    pub console_log_sw: Widget,
    pub console_log_toggle_btn: Widget,
    pub console_log_toggle_lbl: Widget,
    pub console_clear_btn: Widget,
    pub console_visible: bool,
    pub console_log_expanded: bool,
    pub console_saved_height: i32,
    pub sidebar_worker_lbl: Widget,
    pub responsive_boxes: Vec<ResponsiveBox>,
    pub last_stack_width: i32,

    pub worker_rx: Option<mpsc::Receiver<WorkerMsg>>,
    pub worker_busy: bool,
    pub worker_streamed_lines: bool,
    pub async_tx: mpsc::Sender<AsyncMsg>,
    pub async_rx: mpsc::Receiver<AsyncMsg>,

    // Per-workspace state structs
    pub overview: OverviewState,
    pub lifecycle: LifecycleState,
    pub diag: DiagnosticsState,
    pub packages: PackagesState,
    pub persist: PersistenceState,
    pub profiles: ProfilesState,
    pub display: DisplayState,
    pub themes: ThemesState,
    pub security: SecurityState,
    pub snapshots: SnapshotsState,
    pub settings: SettingsState,
    pub installer: InstallerState,
}

// ── Shared Workbench Layout Helpers ─────────────────────────────────────────

fn apply_responsive_box_state(rb: &mut ResponsiveBox, width: i32) {
    let want_vertical = if rb.currently_vertical {
        width < rb.breakpoint + 24
    } else {
        width < rb.breakpoint
    };
    if want_vertical != rb.currently_vertical {
        rb.currently_vertical = want_vertical;
        unsafe {
            gtk_orientable_set_orientation(
                rb.widget,
                if want_vertical {
                    GTK_ORIENTATION_VERTICAL
                } else {
                    GTK_ORIENTATION_HORIZONTAL
                },
            );
            gtk_box_set_homogeneous(
                rb.widget,
                if !want_vertical && rb.homogeneous_when_wide { 1 } else { 0 },
            );
        }
    }
}

pub(crate) fn register_responsive_box(
    ctx: &UiContext,
    widget: Widget,
    breakpoint: i32,
    homogeneous_when_wide: bool,
) {
    let initial_w = {
        let st = ctx.state.borrow();
        if st.last_stack_width > 0 {
            st.last_stack_width
        } else {
            1024
        }
    };
    let vertical = initial_w < breakpoint;
    unsafe {
        gtk_orientable_set_orientation(
            widget,
            if vertical {
                GTK_ORIENTATION_VERTICAL
            } else {
                GTK_ORIENTATION_HORIZONTAL
            },
        );
        gtk_box_set_homogeneous(
            widget,
            if !vertical && homogeneous_when_wide { 1 } else { 0 },
        );
    }
    ctx.state.borrow_mut().responsive_boxes.push(ResponsiveBox {
        widget,
        breakpoint,
        homogeneous_when_wide,
        currently_vertical: vertical,
    });
    let ctx_d = ctx.clone();
    let target_addr = widget.to_addr();
    connect_destroy(widget, move || {
        if !ctx_d.alive.get() {
            return;
        }
        if let Ok(mut st) = ctx_d.state.try_borrow_mut() {
            st.responsive_boxes
                .retain(|rb| rb.widget.to_addr() != target_addr);
        }
    });
}

fn sync_responsive_layout(ctx: &UiContext) {
    let mut st = ctx.state.borrow_mut();
    if st.stack.is_null() {
        return;
    }
    let w = unsafe { gtk_widget_get_width(st.stack) };
    if w <= 0 || (w - st.last_stack_width).abs() < 2 {
        return;
    }
    st.last_stack_width = w;
    for rb in &mut st.responsive_boxes {
        apply_responsive_box_state(rb, w);
    }
}

pub(crate) fn kv_row(key: &str, val_widget: Widget) -> Widget {
    let row = box_new(false, 10);
    let lbl = label_new(key);
    add_css(lbl, "strata-kv-key");
    unsafe {
        gtk_widget_set_size_request(lbl, 136, -1);
        gtk_widget_set_valign(lbl, GTK_ALIGN_CENTER);
    }
    set_expand(val_widget, true, false);
    box_append(row, lbl);
    box_append(row, val_widget);
    row
}

fn build_page_header(
    ctx: &UiContext,
    title: &str,
    subtitle: &str,
    header_right: Option<Widget>,
) -> Widget {
    let hdr = box_new(false, 12);
    add_css(hdr, "strata-page-header");
    let hdr_left = box_new(true, 3);
    set_expand(hdr_left, true, false);
    box_append(hdr_left, title_label(title));
    let sub = label_new(subtitle);
    add_css(sub, "strata-page-subtitle");
    box_append(hdr_left, sub);
    box_append(hdr, hdr_left);
    if let Some(right) = header_right {
        unsafe { gtk_widget_set_valign(right, GTK_ALIGN_CENTER) };
        box_append(hdr, right);
        register_responsive_box(ctx, hdr, 760, false);
    }
    hdr
}

pub(crate) fn page_shell(
    ctx: &UiContext,
    title: &str,
    subtitle: &str,
    header_right: Option<Widget>,
) -> (Widget, Widget) {
    let outer = box_new(true, 0);
    set_expand(outer, true, true);
    let inner = box_new(true, 16);
    unsafe {
        gtk_widget_set_margin_top(inner, 20);
        gtk_widget_set_margin_bottom(inner, 24);
        gtk_widget_set_margin_start(inner, 20);
        gtk_widget_set_margin_end(inner, 20);
    }
    set_expand(inner, true, false);
    box_append(inner, build_page_header(ctx, title, subtitle, header_right));
    box_append(outer, inner);

    let sw = scrolled_page_new(outer);
    (sw, inner)
}

pub(crate) fn page_shell_fill(
    ctx: &UiContext,
    title: &str,
    subtitle: &str,
    header_right: Option<Widget>,
) -> (Widget, Widget) {
    let outer = box_new(true, 14);
    set_expand(outer, true, true);
    unsafe {
        gtk_widget_set_margin_top(outer, 20);
        gtk_widget_set_margin_bottom(outer, 16);
        gtk_widget_set_margin_start(outer, 20);
        gtk_widget_set_margin_end(outer, 20);
    }
    let hdr = build_page_header(ctx, title, subtitle, header_right);
    set_expand(hdr, true, false);
    box_append(outer, hdr);
    (outer, outer)
}

pub(crate) fn section_header_row(title: &str, subtitle: Option<&str>, right: Option<Widget>) -> Widget {
    let hdr = box_new(false, 10);
    let left = box_new(true, 2);
    set_expand(left, true, false);
    box_append(left, section_label(title));
    if let Some(sub) = subtitle {
        box_append(left, muted_label(sub));
    }
    box_append(hdr, left);
    if let Some(r) = right {
        unsafe { gtk_widget_set_valign(r, GTK_ALIGN_CENTER) };
        box_append(hdr, r);
    }
    hdr
}

pub(crate) fn two_col_split(
    ctx: &UiContext,
    left: Widget,
    right: Widget,
    spacing: i32,
    breakpoint: i32,
) -> Widget {
    let row = box_new(false, spacing);
    set_expand(left, true, false);
    set_expand(right, true, false);
    unsafe {
        gtk_widget_set_valign(left, GTK_ALIGN_START);
        gtk_widget_set_valign(right, GTK_ALIGN_START);
    }
    box_append(row, left);
    box_append(row, right);
    register_responsive_box(ctx, row, breakpoint, true);
    row
}

pub(crate) fn responsive_row(
    ctx: &UiContext,
    row: Widget,
    breakpoint: i32,
    homogeneous_when_wide: bool,
) {
    register_responsive_box(ctx, row, breakpoint, homogeneous_when_wide);
}

pub(crate) fn add_stack_page(stack: Widget, child: Widget, name: &str, title: &str) {
    let n = cstr(name);
    let t = cstr(title);
    unsafe { gtk_stack_add_titled(stack, child, n.as_ptr(), t.as_ptr()) };
}

pub(crate) fn apply_palette_css(provider: *mut c_void, palette_id: &str) {
    let meta = get_theme(palette_id);
    set_prefer_dark_theme(meta.mode == "dark");
    let css = generate_gtk4_app_css(meta);
    apply_global_css(provider, &css);
}

// ── Application Entry Point ─────────────────────────────────────────────────

pub fn run_app(
    cfg: AppConfig,
    initial_page: String,
    installer_mode: bool,
    auto_close_ms: Option<u32>,
) -> i32 {
    let app_id = cstr("org.strataos.desktop");
    let app = unsafe { gtk_application_new(app_id.as_ptr(), G_APPLICATION_NON_UNIQUE) };
    if app.is_null() {
        eprintln!("failed to create GtkApplication");
        return 1;
    }

    let css_provider = unsafe { gtk_css_provider_new() };
    let inst_defaults = InstallerWizardState::new_detected(&cfg);
    let (async_tx, async_rx) = mpsc::channel();

    let state = Rc::new(RefCell::new(AppState {
        cfg,
        initial_page: initial_page.clone(),
        installer_mode,
        active_page: initial_page,
        dirty_pages: HashSet::new(),
        window: Widget::NULL,
        css_provider,
        stack: Widget::NULL,
        sidebar_shell: Widget::NULL,
        nav_entries: Vec::new(),
        breadcrumb_page_lbl: Widget::NULL,
        sidebar_meta_lbl: Widget::NULL,
        sync_pill_btn: Widget::NULL,
        sync_pill_lbl: Widget::NULL,
        dry_pill: Widget::NULL,
        dry_run_sw: Widget::NULL,
        ram_telemetry_lbl: Widget::NULL,
        status_strip: Widget::NULL,
        status_strip_icon: Widget::NULL,
        status_strip_lbl: Widget::NULL,
        console_spinner: Widget::NULL,
        console_lbl: Widget::NULL,
        console_progress: Widget::NULL,
        console_log_tv: Widget::NULL,
        workspace_paned: Widget::NULL,
        console_panel: Widget::NULL,
        console_log_sw: Widget::NULL,
        console_log_toggle_btn: Widget::NULL,
        console_log_toggle_lbl: Widget::NULL,
        console_clear_btn: Widget::NULL,
        console_visible: true,
        console_log_expanded: false,
        console_saved_height: 120,
        sidebar_worker_lbl: Widget::NULL,
        responsive_boxes: Vec::new(),
        last_stack_width: 0,
        worker_rx: None,
        worker_busy: false,
        worker_streamed_lines: false,
        async_tx,
        async_rx,
        overview: OverviewState::default(),
        lifecycle: LifecycleState::default(),
        diag: DiagnosticsState::default(),
        packages: PackagesState::default(),
        persist: PersistenceState::default(),
        profiles: ProfilesState::default(),
        display: DisplayState::default(),
        themes: ThemesState::default(),
        security: SecurityState::default(),
        snapshots: SnapshotsState::default(),
        settings: SettingsState::default(),
        installer: InstallerState {
            gpus_cache: inst_defaults.gpus,
            prime_cache: inst_defaults.prime,
            ..InstallerState::default()
        },
    }));

    let ctx = UiContext {
        state,
        refreshing: Rc::new(Cell::new(false)),
        alive: Rc::new(Cell::new(true)),
    };

    let ctx_act = ctx.clone();
    connect_activate(app, move |app_ptr| {
        build_main_window(app_ptr, &ctx_act);
        if let Some(ms) = auto_close_ms {
            let app_close = app_ptr;
            add_timeout(ms, move || {
                unsafe { g_application_quit(app_close) };
                false
            });
        }
    });

    let rc = unsafe { g_application_run(app, 0, std::ptr::null_mut()) };
    unsafe { g_object_unref(app) };
    rc
}

// ── Main Workbench Shell ────────────────────────────────────────────────────

fn build_main_window(app: *mut c_void, ctx: &UiContext) {
    let installer_mode = ctx.state.borrow().installer_mode;
    let win = unsafe { gtk_application_window_new(app) };
    let title = cstr(&if installer_mode {
        format!("StrataOS {} — System Installer", VERSION)
    } else {
        format!("StrataOS {} — Control Center", VERSION)
    });
    let icon = cstr(if installer_mode {
        "strata-installer"
    } else {
        "strata-desktop"
    });
    unsafe {
        gtk_window_set_title(win, title.as_ptr());
        gtk_window_set_default_size(win, 1280, 820);
        gtk_widget_set_size_request(win, 820, 560);
        gtk_window_set_icon_name(win, icon.as_ptr());
    }
    add_css(win, "strata-window");

    // Apply theme polarity & CSS inside activate so desktop portal defaults never override us
    {
        let st = ctx.state.borrow();
        let pal = current_theme_id(&st.cfg);
        apply_palette_css(st.css_provider, &pal);
    }

    // ── Minimal Top Workbench Header ────────────────────────────────────────
    let header = unsafe { gtk_header_bar_new() };
    add_css(header, "strata-header");
    unsafe { gtk_header_bar_set_show_title_buttons(header, 1) };

    let sidebar_toggle = icon_button_new("view-sidebar-symbolic", "Toggle navigation sidebar");
    unsafe { gtk_header_bar_pack_start(header, sidebar_toggle) };

    let crumb_box = box_new(false, 6);
    let crumb_root = label_single_line("StrataOS");
    add_css(crumb_root, "strata-breadcrumb-root");
    let crumb_sep = label_single_line("/");
    add_css(crumb_sep, "strata-breadcrumb-sep");
    let crumb_page = label_single_line("Overview");
    add_css(crumb_page, "strata-breadcrumb-page");
    box_append(crumb_box, crumb_root);
    box_append(crumb_box, crumb_sep);
    box_append(crumb_box, crumb_page);
    unsafe { gtk_header_bar_pack_start(header, crumb_box) };

    // Center: Global Command & Quick-Jump Search trigger (Ctrl+K)
    let cmd_btn = unsafe { gtk_button_new() };
    add_css(cmd_btn, "strata-cmd-trigger");
    let cmd_inner = box_new(false, 8);
    let cmd_ico = icon_sized("system-search-symbolic", 14);
    let cmd_txt = label_single_line("Jump to workspace or action...");
    set_expand(cmd_txt, true, false);
    let cmd_kbd = label_single_line("Ctrl+K");
    add_css(cmd_kbd, "strata-kbd");
    box_append(cmd_inner, cmd_ico);
    box_append(cmd_inner, cmd_txt);
    box_append(cmd_inner, cmd_kbd);
    unsafe { gtk_button_set_child(cmd_btn, cmd_inner) };
    set_tooltip(cmd_btn, "Open global workspace & command palette (Ctrl+K)");
    unsafe { gtk_header_bar_set_title_widget(header, cmd_btn) };

    // Right: RAM guard telemetry (in installer mode), Sync State Pill, Simulation Toggle, Refresh
    let ram_lbl = label_single_line("");
    add_css(ram_lbl, "strata-code-pill");
    set_visible(ram_lbl, installer_mode);
    if installer_mode {
        label_set_text(ram_lbl, &read_memory_telemetry().format_compact());
        unsafe { gtk_header_bar_pack_end(header, ram_lbl) };
    }

    let refresh_btn = icon_button_new("view-refresh-symbolic", "Refresh active workspace state");
    unsafe { gtk_header_bar_pack_end(header, refresh_btn) };

    let console_header_btn = icon_button_new(
        "utilities-terminal-symbolic",
        "Toggle diagnostics & operation console panel (Ctrl+J)",
    );
    unsafe { gtk_header_bar_pack_end(header, console_header_btn) };

    let dry_active_init = ctx.state.borrow().cfg.dry_run.value;
    let dry_row = box_new(false, 6);
    add_css(dry_row, "strata-sim-pill");
    if dry_active_init {
        add_css(dry_row, "strata-sim-pill-active");
    }
    let dry_lbl = muted_single_line("Simulation");
    let dry_sw = switch_new(dry_active_init);
    set_tooltip(
        dry_sw,
        "Simulation (Dry-Run): validate and preview changes without modifying files or system state",
    );
    box_append(dry_row, dry_lbl);
    box_append(dry_row, dry_sw);
    unsafe { gtk_header_bar_pack_end(header, dry_row) };

    let sync_btn = unsafe { gtk_button_new() };
    add_css(sync_btn, "strata-sync-pill");
    let sync_lbl = label_single_line("Synced");
    unsafe { gtk_button_set_child(sync_btn, sync_lbl) };
    set_tooltip(
        sync_btn,
        "Desired manifest.json vs backup state — click to inspect changes or rebuild",
    );
    unsafe { gtk_header_bar_pack_end(header, sync_btn) };

    unsafe { gtk_window_set_titlebar(win, header) };

    // ── Main Workspace Paned Layout ─────────────────────────────────────────
    let root_vbox = box_new(true, 0);
    let paned = unsafe { gtk_paned_new(GTK_ORIENTATION_HORIZONTAL) };
    unsafe {
        gtk_paned_set_position(paned, 232);
        gtk_paned_set_resize_start_child(paned, 0);
        gtk_paned_set_shrink_start_child(paned, 0);
    }
    set_expand(paned, true, true);

    // ── Persistent Logically Grouped Sidebar ────────────────────────────────
    let sidebar_shell = box_new(true, 0);
    add_css(sidebar_shell, "strata-sidebar-shell");
    unsafe { gtk_widget_set_size_request(sidebar_shell, 224, -1) };

    let sidebar_box = box_new(true, 1);
    add_css(sidebar_box, "strata-sidebar");

    // Compact Identity Header
    let id_row = box_new(false, 9);
    add_css(id_row, "strata-sidebar-identity");
    let id_ico = icon_sized("strata-desktop", 22);
    let id_col = box_new(true, 1);
    let id_title = label_single_line(&format!("StrataOS {}", VERSION));
    add_css(id_title, "strata-brand-title");
    let sidebar_meta_lbl = label_single_line("Loading state...");
    add_css(sidebar_meta_lbl, "strata-brand-meta");
    box_append(id_col, id_title);
    box_append(id_col, sidebar_meta_lbl);
    box_append(id_row, id_ico);
    box_append(id_row, id_col);
    box_append(sidebar_box, id_row);

    // 4 Logical Workbench Groups covering all 12 Workspaces
    let nav_groups: &[(&str, &[(&str, &str, &str, &str)])] = &[
        (
            "SYSTEM",
            &[
                ("overview", "Overview", "computer-symbolic", "status diff pending manifest summary"),
                ("lifecycle", "Lifecycle", "system-software-update-symbolic", "rebuild switch boot flake generations rollback gc clean"),
                ("diagnostics", "Diagnostics", "utilities-system-monitor-symbolic", "doctor health audit drift fix home"),
            ],
        ),
        (
            "DECLARATIVE STATE",
            &[
                ("packages", "Packages", "package-x-generic-symbolic", "extraPackages software nix install add remove search verify bundle catalog import export"),
                ("persistence", "Persistence", "folder-symbolic", "persist ephemeral tmpfs bind mount preset"),
                ("profiles", "Profiles & Features", "view-grid-symbolic", "desktop laptop gaming workstation server sched_ext performance"),
            ],
        ),
        (
            "ENVIRONMENT",
            &[
                ("display", "Display & Monitors", "video-display-symbolic", "wayland kwin resolution scale vrr rotation motion"),
                ("themes", "Design Themes", "applications-graphics-symbolic", "palette dark light daylight wcag colors obsidian alabaster"),
                ("security", "Security & SSH", "security-high-symbolic", "hardening firewall nftables openssh keys password yescrypt"),
            ],
        ),
        (
            "STORAGE & PROVISIONING",
            &[
                ("snapshots", "Btrfs Snapshots", "drive-harddisk-symbolic", "checkpoint cow backup prune restore persist"),
                ("settings", "Configuration", "preferences-system-symbolic", "setup raw json manifest studio runtime env hardware network sqm qos"),
                ("installer", "System Installer", "drive-optical-symbolic", "install livecd disko luks format partition preseed repair"),
            ],
        ),
    ];

    let mut nav_entries: Vec<NavEntry> = Vec::new();
    for (group_title, items) in nav_groups {
        let hdr = label_single_line(group_title);
        add_css(hdr, "strata-nav-group");
        box_append(sidebar_box, hdr);
        for (page_id, label, icon_name, keywords) in *items {
            let (btn, badge) = nav_item_button(icon_name, label);
            let ctx_nav = ctx.clone();
            let target_id = (*page_id).to_string();
            connect_clicked(btn, move || {
                switch_to_page(&ctx_nav, &target_id);
            });
            box_append(sidebar_box, btn);
            nav_entries.push(NavEntry {
                id: (*page_id).to_string(),
                title: (*label).to_string(),
                group: (*group_title).to_string(),
                keywords: (*keywords).to_string(),
                btn,
                badge,
            });
        }
    }

    let sidebar_sw = scrolled_page_new(sidebar_box);
    set_expand(sidebar_sw, true, true);
    box_append(sidebar_shell, sidebar_sw);

    // Sidebar Footer: Console Drawer Toggle & Worker Indicator
    let sb_footer = box_new(false, 8);
    add_css(sb_footer, "strata-sidebar-footer");
    let sb_worker_lbl = muted_single_line("Console: Idle");
    set_expand(sb_worker_lbl, true, false);
    let sb_log_btn = icon_button_new(
        "utilities-terminal-symbolic",
        "Toggle diagnostics & operation console panel (Ctrl+J)",
    );
    box_append(sb_footer, sb_worker_lbl);
    box_append(sb_footer, sb_log_btn);
    box_append(sidebar_shell, sb_footer);

    if installer_mode {
        set_visible(sidebar_shell, false);
    }

    // ── Content Column: Inline Status Strip + Resizable Workspace / Console Paned
    let status_strip = box_new(false, 10);
    add_css(status_strip, "strata-status-strip");
    let status_icon = icon_sized("emblem-ok-symbolic", 15);
    unsafe { gtk_widget_set_valign(status_icon, GTK_ALIGN_CENTER) };
    let status_lbl = label_new("");
    unsafe {
        gtk_widget_set_valign(status_lbl, GTK_ALIGN_CENTER);
        gtk_label_set_wrap(status_lbl, 1);
        gtk_label_set_lines(status_lbl, 2);
        gtk_label_set_ellipsize(status_lbl, PANGO_ELLIPSIZE_END);
    }
    set_expand(status_lbl, true, false);
    let status_close = icon_button_new("window-close-symbolic", "Dismiss message");
    unsafe { gtk_widget_set_valign(status_close, GTK_ALIGN_CENTER) };
    let strip_target = status_strip;
    connect_clicked(status_close, move || set_visible(strip_target, false));
    box_append(status_strip, status_icon);
    box_append(status_strip, status_lbl);
    box_append(status_strip, status_close);
    set_visible(status_strip, false);

    let stack = unsafe { gtk_stack_new() };
    unsafe {
        gtk_stack_set_transition_type(stack, GTK_STACK_TRANSITION_TYPE_CROSSFADE);
        gtk_stack_set_transition_duration(stack, 120);
        gtk_stack_set_hhomogeneous(stack, 0);
        gtk_stack_set_vhomogeneous(stack, 0);
        gtk_widget_set_size_request(stack, -1, 220);
    }
    set_expand(stack, true, true);

    // Resizable, Collapsible Operation Console & Diagnostics Panel
    let console_panel = box_new(true, 4);
    add_css(console_panel, "strata-console");
    set_expand(console_panel, true, false);

    let console_bar = box_new(false, 8);
    add_css(console_bar, "strata-console-bar");
    set_expand(console_bar, true, false);
    let spinner = unsafe { gtk_spinner_new() };
    let console_lbl = muted_single_line("Ready");
    unsafe {
        gtk_widget_set_valign(spinner, GTK_ALIGN_CENTER);
        gtk_widget_set_valign(console_lbl, GTK_ALIGN_CENTER);
        gtk_label_set_ellipsize(console_lbl, PANGO_ELLIPSIZE_END);
    }
    set_expand(console_lbl, true, false);
    let pbar = unsafe { gtk_progress_bar_new() };
    unsafe {
        gtk_widget_set_valign(pbar, GTK_ALIGN_CENTER);
        gtk_progress_bar_set_show_text(pbar, 1);
        gtk_widget_set_size_request(pbar, 200, -1);
        gtk_widget_set_visible(spinner, 0);
        gtk_widget_set_visible(pbar, 0);
    }

    let log_toggle_btn = unsafe { gtk_button_new() };
    add_css(log_toggle_btn, "strata-chip-btn");
    unsafe { gtk_widget_set_valign(log_toggle_btn, GTK_ALIGN_CENTER) };
    let log_toggle_lbl = label_single_line("Operation Output Log ▸");
    unsafe { gtk_button_set_child(log_toggle_btn, log_toggle_lbl) };
    set_tooltip(log_toggle_btn, "Expand or collapse Operation Output Log");

    let clear_log_btn = chip_button_new("Clear");
    set_tooltip(clear_log_btn, "Clear operation output log");
    set_visible(clear_log_btn, false);

    let hide_console_btn = icon_button_new(
        "pan-down-symbolic",
        "Collapse diagnostics & operation console panel (Ctrl+J)",
    );

    box_append(console_bar, spinner);
    box_append(console_bar, console_lbl);
    box_append(console_bar, pbar);
    box_append(console_bar, log_toggle_btn);
    box_append(console_bar, clear_log_btn);
    box_append(console_bar, hide_console_btn);
    box_append(console_panel, console_bar);

    let log_tv = text_view_new(false, true);
    add_css(log_tv, "strata-log-view");
    let log_sw = scrolled_new(log_tv);
    unsafe {
        gtk_scrolled_window_set_policy(log_sw, GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
        gtk_scrolled_window_set_min_content_height(log_sw, 64);
        gtk_scrolled_window_set_propagate_natural_height(log_sw, 0);
    }
    set_expand(log_sw, true, true);
    set_visible(log_sw, false);
    box_append(console_panel, log_sw);

    let workspace_paned = unsafe { gtk_paned_new(GTK_ORIENTATION_VERTICAL) };
    add_css(workspace_paned, "strata-workspace-paned");
    set_expand(workspace_paned, true, true);
    unsafe {
        gtk_paned_set_wide_handle(workspace_paned, 1);
        gtk_paned_set_resize_start_child(workspace_paned, 1);
        gtk_paned_set_shrink_start_child(workspace_paned, 0);
        gtk_paned_set_resize_end_child(workspace_paned, 0);
        gtk_paned_set_shrink_end_child(workspace_paned, 0);
        gtk_paned_set_start_child(workspace_paned, stack);
        gtk_paned_set_end_child(workspace_paned, console_panel);
        gtk_paned_set_position(workspace_paned, -1);
    }

    let content_vbox = box_new(true, 0);
    set_expand(content_vbox, true, true);
    box_append(content_vbox, status_strip);
    box_append(content_vbox, workspace_paned);

    unsafe {
        gtk_paned_set_start_child(paned, sidebar_shell);
        gtk_paned_set_end_child(paned, content_vbox);
    }

    box_append(root_vbox, paned);
    unsafe { gtk_window_set_child(win, root_vbox) };

    // Wire sidebar toggle & console panel toggles
    let sb_toggle_target = sidebar_shell;
    connect_clicked(sidebar_toggle, move || unsafe {
        let vis = gtk_widget_get_visible(sb_toggle_target);
        gtk_widget_set_visible(sb_toggle_target, if vis != 0 { 0 } else { 1 });
    });

    let ctx_lt = ctx.clone();
    connect_clicked(log_toggle_btn, move || {
        let cur = ctx_lt.state.borrow().console_log_expanded;
        set_console_log_expanded(&ctx_lt, !cur);
    });

    let tv_clear = log_tv;
    connect_clicked(clear_log_btn, move || {
        text_view_set_text(tv_clear, "");
    });

    let ctx_hc = ctx.clone();
    connect_clicked(hide_console_btn, move || {
        set_console_panel_visible(&ctx_hc, false);
    });

    let ctx_sbl = ctx.clone();
    connect_clicked(sb_log_btn, move || {
        let vis = ctx_sbl.state.borrow().console_visible;
        set_console_panel_visible(&ctx_sbl, !vis);
    });

    let ctx_ch = ctx.clone();
    connect_clicked(console_header_btn, move || {
        let vis = ctx_ch.state.borrow().console_visible;
        set_console_panel_visible(&ctx_ch, !vis);
    });

    {
        let mut st = ctx.state.borrow_mut();
        st.window = win;
        st.stack = stack;
        st.sidebar_shell = sidebar_shell;
        st.nav_entries = nav_entries;
        st.breadcrumb_page_lbl = crumb_page;
        st.sidebar_meta_lbl = sidebar_meta_lbl;
        st.sync_pill_btn = sync_btn;
        st.sync_pill_lbl = sync_lbl;
        st.dry_pill = dry_row;
        st.dry_run_sw = dry_sw;
        st.ram_telemetry_lbl = ram_lbl;
        st.status_strip = status_strip;
        st.status_strip_icon = status_icon;
        st.status_strip_lbl = status_lbl;
        st.console_spinner = spinner;
        st.console_lbl = console_lbl;
        st.console_progress = pbar;
        st.console_log_tv = log_tv;
        st.workspace_paned = workspace_paned;
        st.console_panel = console_panel;
        st.console_log_sw = log_sw;
        st.console_log_toggle_btn = log_toggle_btn;
        st.console_log_toggle_lbl = log_toggle_lbl;
        st.console_clear_btn = clear_log_btn;
        st.sidebar_worker_lbl = sb_worker_lbl;
    }

    // Build all 12 redesigned workspaces
    pages_system::build_page_overview(stack, ctx);
    pages_system::build_page_lifecycle(stack, ctx);
    pages_system::build_page_diagnostics(stack, ctx);
    pages_state::build_page_packages(stack, ctx);
    pages_state::build_page_persistence(stack, ctx);
    pages_state::build_page_profiles_features(stack, ctx);
    pages_env::build_page_display(stack, ctx);
    pages_env::build_page_themes(stack, ctx);
    pages_env::build_page_security(stack, ctx);
    pages_ops::build_page_snapshots(stack, ctx);
    pages_ops::build_page_settings_config(stack, ctx);
    pages_ops::build_page_installer(stack, ctx);

    // Wire Header Actions
    let ctx_cmd = ctx.clone();
    connect_clicked(cmd_btn, move || open_command_palette(&ctx_cmd));

    let ctx_sync = ctx.clone();
    connect_clicked(sync_btn, move || switch_to_page(&ctx_sync, "overview"));

    let ctx_dry = ctx.clone();
    connect_switch_active(dry_sw, move |active| {
        if ctx_dry.refreshing.get() {
            return;
        }
        let dry_pill = {
            let mut st = ctx_dry.state.borrow_mut();
            st.cfg.dry_run.set(active, crate::config::Origin::Override);
            st.dry_pill
        };
        if active {
            add_css(dry_pill, "strata-sim-pill-active");
        } else {
            remove_css(dry_pill, "strata-sim-pill-active");
        }
        set_status(
            &ctx_dry,
            true,
            if active {
                "Simulation (Dry-Run) mode active — all changes are validated and previewed only."
            } else {
                "Live mode active — changes write atomically to manifest.json and system."
            },
        );
        mark_all_dirty_and_refresh_active(&ctx_dry);
    });

    let ctx_ref = ctx.clone();
    connect_clicked(refresh_btn, move || {
        mark_all_dirty_and_refresh_active(&ctx_ref);
        let active = ctx_ref.state.borrow().active_page.clone();
        if active == "diagnostics" {
            trigger_async_diagnostics(&ctx_ref, false, false, false, Some("Refreshed diagnostics."));
        } else if active == "installer" {
            trigger_async_preflight(&ctx_ref, Some("Re-scanned hardware and block devices."));
        } else {
            set_status(&ctx_ref, true, "Refreshed active workspace from disk and kernel.");
        }
    });

    // Global Keyboard Shortcuts: Ctrl+K (Command Palette), Ctrl+J (Console Panel)
    let ctx_key = ctx.clone();
    connect_key_pressed(win, move |keyval, state| {
        let ctrl = (state & GDK_CONTROL_MASK) != 0;
        if ctrl && (keyval == GDK_KEY_K_LOWER || keyval == GDK_KEY_K_UPPER) {
            open_command_palette(&ctx_key);
            return true;
        }
        if ctrl && (keyval == GDK_KEY_J_LOWER || keyval == GDK_KEY_J_UPPER) {
            let vis = ctx_key.state.borrow().console_visible;
            set_console_panel_visible(&ctx_key, !vis);
            return true;
        }
        false
    });

    // Mark all pages dirty, select initial workspace (instant, non-blocking startup!)
    mark_all_dirty(ctx);
    let init_page = ctx.state.borrow().initial_page.clone();
    switch_to_page(ctx, &init_page);
    refresh_shell_chrome(ctx);

    // Poll async channels every 40ms (zero blocking on GTK main thread)
    let ctx_poll = ctx.clone();
    let poll_id = add_timeout(40, move || {
        if !ctx_poll.alive.get() {
            return false;
        }
        poll_workers(&ctx_poll);
        true
    });

    // Periodic RAM/Swap telemetry refresh every 2.5s when in installer mode
    let ctx_mem = ctx.clone();
    let mem_poll_id = if installer_mode {
        Some(add_timeout(2500, move || {
            if !ctx_mem.alive.get() {
                return false;
            }
            let lbl = ctx_mem.state.borrow().ram_telemetry_lbl;
            if !lbl.is_null() {
                label_set_text(lbl, &read_memory_telemetry().format_compact());
            }
            true
        }))
    } else {
        None
    };

    let alive_destroy = ctx.alive.clone();
    connect_destroy(win, move || {
        alive_destroy.set(false);
        unsafe { g_source_remove(poll_id) };
        if let Some(mid) = mem_poll_id {
            unsafe { g_source_remove(mid) };
        }
    });

    unsafe { gtk_window_present(win) };
}

// ── Global Command Palette (Ctrl+K) ─────────────────────────────────────────

pub(crate) fn open_command_palette(ctx: &UiContext) {
    let (parent, entries) = {
        let st = ctx.state.borrow();
        let list: Vec<(String, String, String, String)> = st
            .nav_entries
            .iter()
            .map(|e| (e.id.clone(), e.title.clone(), e.group.clone(), e.keywords.clone()))
            .collect();
        (st.window, list)
    };

    let dlg = unsafe { gtk_window_new() };
    let c_title = cstr("Command Palette");
    unsafe {
        gtk_window_set_title(dlg, c_title.as_ptr());
        gtk_window_set_default_size(dlg, 540, 420);
        gtk_window_set_modal(dlg, 1);
        if !parent.is_null() {
            gtk_window_set_transient_for(dlg, parent);
        }
    }
    add_css(dlg, "strata-window");
    add_css(dlg, "strata-cmd-modal");

    let root = box_new(true, 10);
    set_all_margins(root, 14);

    let search = entry_new("Search 12 workspaces & quick actions (Esc to close)...", "");
    set_expand(search, true, false);
    box_append(root, search);

    let results_box = box_new(true, 4);
    let sw = scrolled_new(results_box);
    set_expand(sw, true, true);
    box_append(root, sw);

    let quick_actions: Vec<(&'static str, &'static str, &'static str)> = vec![
        ("action:diag", "Run System Health Check", "ACTION · Diagnostics"),
        ("action:pkg-verify", "Verify Declared Nix Packages", "ACTION · Packages"),
        ("action:sim", "Toggle Simulation (Dry-Run) Mode", "ACTION · Safety"),
        ("action:console", "Toggle Operation Output Console", "ACTION · Console"),
        ("action:refresh", "Refresh Active Workspace", "ACTION · Sync"),
    ];

    let populate = {
        let ctx_p = ctx.clone();
        let entries_c = entries.clone();
        let actions_c = quick_actions.clone();
        move |query: &str| {
            clear_box(results_box);
            let q = query.trim().to_ascii_lowercase();
            let mut count = 0usize;

            for (id, title, group, kw) in &entries_c {
                let hay = format!("{} {} {} {}", id, title, group, kw).to_ascii_lowercase();
                if !q.is_empty() && !hay.contains(&q) {
                    continue;
                }
                let btn = unsafe { gtk_button_new() };
                add_css(btn, "strata-cmd-row");
                let row = box_new(false, 10);
                let tl = label_single_line(title);
                set_expand(tl, true, false);
                let gl = muted_single_line(group);
                box_append(row, tl);
                box_append(row, gl);
                unsafe { gtk_button_set_child(btn, row) };

                let ctx_go = ctx_p.clone();
                let target = id.clone();
                connect_clicked(btn, move || {
                    unsafe { gtk_window_destroy(dlg) };
                    switch_to_page(&ctx_go, &target);
                });
                box_append(results_box, btn);
                count += 1;
            }

            for (aid, title, tag) in &actions_c {
                let hay = format!("{} {} {}", aid, title, tag).to_ascii_lowercase();
                if !q.is_empty() && !hay.contains(&q) {
                    continue;
                }
                let btn = unsafe { gtk_button_new() };
                add_css(btn, "strata-cmd-row");
                let row = box_new(false, 10);
                let tl = label_single_line(title);
                set_expand(tl, true, false);
                let gl = code_pill_label(tag);
                box_append(row, tl);
                box_append(row, gl);
                unsafe { gtk_button_set_child(btn, row) };

                let ctx_go = ctx_p.clone();
                let act = *aid;
                connect_clicked(btn, move || {
                    unsafe { gtk_window_destroy(dlg) };
                    match act {
                        "action:diag" => {
                            switch_to_page(&ctx_go, "diagnostics");
                            trigger_async_diagnostics(&ctx_go, false, false, false, None);
                        }
                        "action:pkg-verify" => {
                            switch_to_page(&ctx_go, "packages");
                            trigger_async_package_verify(&ctx_go);
                        }
                        "action:sim" => {
                            let sw = ctx_go.state.borrow().dry_run_sw;
                            switch_set(sw, !switch_get(sw));
                        }
                        "action:console" => {
                            let vis = ctx_go.state.borrow().console_visible;
                            set_console_panel_visible(&ctx_go, !vis);
                        }
                        "action:refresh" => {
                            mark_all_dirty_and_refresh_active(&ctx_go);
                        }
                        _ => {}
                    }
                });
                box_append(results_box, btn);
                count += 1;
            }

            if count == 0 {
                box_append(
                    results_box,
                    empty_state_box(
                        "system-search-symbolic",
                        "No Matching Workspaces or Actions",
                        "Try searching for overview, packages, persistence, themes, snapshots, or installer.",
                    ),
                );
            }
        }
    };

    populate("");

    let pop_changed = populate.clone();
    connect_changed(search, move || {
        pop_changed(&get_editable_text(search));
    });

    // Pressing Enter jumps to the first matching workspace immediately
    let ctx_enter = ctx.clone();
    let entries_enter = entries;
    connect_entry_activate(search, move || {
        let q = get_editable_text(search).trim().to_ascii_lowercase();
        if let Some((id, _, _, _)) = entries_enter.iter().find(|(id, title, group, kw)| {
            q.is_empty()
                || format!("{} {} {} {}", id, title, group, kw)
                    .to_ascii_lowercase()
                    .contains(&q)
        }) {
            unsafe { gtk_window_destroy(dlg) };
            switch_to_page(&ctx_enter, id);
        }
    });

    connect_key_pressed(dlg, move |keyval, _| {
        if keyval == GDK_KEY_ESCAPE {
            unsafe { gtk_window_destroy(dlg) };
            return true;
        }
        false
    });

    unsafe {
        gtk_window_set_child(dlg, root);
        gtk_window_present(dlg);
        gtk_widget_grab_focus(search);
    }
}

// ── Navigation, Dirty Tracking & Shell Chrome ───────────────────────────────

pub(crate) fn switch_to_page(ctx: &UiContext, name: &str) {
    let (stack, page_title, nav_widgets) = {
        let mut st = ctx.state.borrow_mut();
        st.active_page = name.to_string();
        let title = st
            .nav_entries
            .iter()
            .find(|e| e.id == name)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| name.to_string());
        let widgets: Vec<(String, Widget)> = st
            .nav_entries
            .iter()
            .map(|e| (e.id.clone(), e.btn))
            .collect();
        (st.stack, title, widgets)
    };

    let cs = cstr(name);
    unsafe { gtk_stack_set_visible_child_name(stack, cs.as_ptr()) };
    label_set_text(ctx.state.borrow().breadcrumb_page_lbl, &page_title);

    for (id, btn) in nav_widgets {
        if id == name {
            add_css(btn, "strata-nav-active");
        } else {
            remove_css(btn, "strata-nav-active");
        }
    }

    refresh_page_if_dirty(ctx, name);
}

pub(crate) fn mark_all_dirty(ctx: &UiContext) {
    let mut st = ctx.state.borrow_mut();
    st.diag.last_report = None;
    for p in [
        "overview",
        "lifecycle",
        "diagnostics",
        "packages",
        "persistence",
        "profiles",
        "display",
        "themes",
        "security",
        "snapshots",
        "settings",
        "installer",
    ] {
        st.dirty_pages.insert(p.to_string());
    }
}

pub(crate) fn mark_all_dirty_and_refresh_active(ctx: &UiContext) {
    mark_all_dirty(ctx);
    refresh_shell_chrome(ctx);
    let active = ctx.state.borrow().active_page.clone();
    refresh_page_if_dirty(ctx, &active);
}

pub(crate) fn refresh_page_if_dirty(ctx: &UiContext, page: &str) {
    let was_dirty = ctx.state.borrow_mut().dirty_pages.remove(page);
    if !was_dirty {
        return;
    }
    ctx.refreshing.set(true);
    match page {
        "overview" => pages_system::refresh_overview(ctx),
        "lifecycle" => pages_system::refresh_lifecycle(ctx),
        "diagnostics" => {
            // Render cached report immediately if available, or trigger async scan off main thread
            let cached = ctx.state.borrow().diag.last_report.clone();
            if let Some(rep) = cached {
                pages_system::render_diagnostics_report(ctx, &rep);
            } else {
                trigger_async_diagnostics(ctx, false, false, false, None);
            }
        }
        "packages" => pages_state::refresh_packages(ctx),
        "persistence" => pages_state::refresh_persistence(ctx),
        "profiles" => pages_state::refresh_profiles_features(ctx),
        "display" => pages_env::refresh_display(ctx),
        "themes" => pages_env::refresh_themes(ctx),
        "security" => pages_env::refresh_security(ctx),
        "snapshots" => pages_ops::refresh_snapshots(ctx),
        "settings" => pages_ops::refresh_settings_config(ctx),
        "installer" => {
            trigger_async_preflight(ctx, None);
        }
        _ => {}
    }
    ctx.refreshing.set(false);
}

pub(crate) fn refresh_shell_chrome(ctx: &UiContext) {
    let (cfg, dry_sw, dry_pill, sb_meta, sync_btn, sync_lbl) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.dry_run_sw,
            st.dry_pill,
            st.sidebar_meta_lbl,
            st.sync_pill_btn,
            st.sync_pill_lbl,
        )
    };

    ctx.refreshing.set(true);
    if !dry_sw.is_null() {
        switch_set(dry_sw, cfg.dry_run.value);
    }
    if !dry_pill.is_null() {
        if cfg.dry_run.value {
            add_css(dry_pill, "strata-sim-pill-active");
        } else {
            remove_css(dry_pill, "strata-sim-pill-active");
        }
    }
    ctx.refreshing.set(false);

    let status: SystemStatusReport = get_system_status(&cfg);
    if !sb_meta.is_null() {
        label_set_text(
            sb_meta,
            &format!("{} · Gen {}", status.hostname, status.current_generation),
        );
    }

    let diff_res = get_manifest_diff(&cfg);

    remove_css(sync_btn, "strata-sync-pending");
    remove_css(sync_btn, "strata-sync-error");
    let pending_badge_count = if !status.manifest_valid && status.manifest_exists {
        add_css(sync_btn, "strata-sync-error");
        label_set_text(sync_lbl, "Schema Error");
        set_tooltip(
            sync_btn,
            &format!(
                "Manifest validation error: {}",
                status.manifest_errors.join("; ")
            ),
        );
        0
    } else if !status.manifest_exists {
        add_css(sync_btn, "strata-sync-pending");
        label_set_text(sync_lbl, "Uninitialized");
        set_tooltip(
            sync_btn,
            "manifest.json does not exist yet — click to initialize in Overview",
        );
        0
    } else {
        match &diff_res {
            Ok(diff) => match diff.pending_state {
                PendingState::RebuildNeeded => {
                    add_css(sync_btn, "strata-sync-pending");
                    let n = diff.changes.len().max(1);
                    label_set_text(sync_lbl, &format!("{} Pending", n));
                    let keys: Vec<&str> = diff
                        .changes
                        .iter()
                        .take(4)
                        .map(|c| c.key.as_str())
                        .collect();
                    set_tooltip(
                        sync_btn,
                        &format!(
                            "{}\nBaseline: {}\nChanged: {}{}",
                            diff.reason,
                            diff.source.label(),
                            keys.join(", "),
                            if diff.changes.len() > 4 { ", ..." } else { "" }
                        ),
                    );
                    n
                }
                PendingState::RebootRequired => {
                    add_css(sync_btn, "strata-sync-pending");
                    label_set_text(sync_lbl, "Reboot Needed");
                    set_tooltip(
                        sync_btn,
                        &format!("{}\nBaseline: {}", diff.reason, diff.source.label()),
                    );
                    1
                }
                PendingState::Synced => {
                    label_set_text(sync_lbl, "Manifest Synced");
                    set_tooltip(
                        sync_btn,
                        &format!("{}\nBaseline: {}", diff.reason, diff.source.label()),
                    );
                    0
                }
                PendingState::NoBaseline => {
                    label_set_text(sync_lbl, "Manifest Clean");
                    set_tooltip(sync_btn, &diff.reason);
                    0
                }
            },
            Err(e) => {
                add_css(sync_btn, "strata-sync-error");
                label_set_text(sync_lbl, "Sync Error");
                set_tooltip(sync_btn, e);
                0
            }
        }
    };

    // Update sidebar micro-badges
    set_nav_badge(
        ctx,
        "overview",
        if pending_badge_count > 0 {
            Some((format!("{}", pending_badge_count), "warn"))
        } else {
            None
        },
    );
    set_nav_badge(
        ctx,
        "snapshots",
        if status.snapshot_count > 0 {
            Some((format!("{}", status.snapshot_count), ""))
        } else {
            None
        },
    );

    let pkg_doc = load_or_default_manifest(&cfg);
    let declared_pkgs = list_packages(&pkg_doc);
    let pkg_sync = compute_package_sync_for_config(&cfg, &pkg_doc);
    let pkg_badge = if pkg_sync.has_baseline && pkg_sync.pending_count() > 0 {
        Some((format!("Δ{}", pkg_sync.pending_count()), "warn"))
    } else if !declared_pkgs.is_empty() {
        Some((format!("{}", declared_pkgs.len()), ""))
    } else {
        None
    };
    set_nav_badge(ctx, "packages", pkg_badge);
}

pub(crate) fn set_nav_badge(ctx: &UiContext, page_id: &str, badge: Option<(String, &str)>) {
    let widget = {
        let st = ctx.state.borrow();
        st.nav_entries
            .iter()
            .find(|e| e.id == page_id)
            .map(|e| e.badge)
    };
    let Some(lbl) = widget else { return };
    remove_css(lbl, "strata-nav-badge-ok");
    remove_css(lbl, "strata-nav-badge-warn");
    remove_css(lbl, "strata-nav-badge-fail");
    match badge {
        Some((txt, tone)) => {
            label_set_text(lbl, &txt);
            match tone {
                "ok" => add_css(lbl, "strata-nav-badge-ok"),
                "warn" => add_css(lbl, "strata-nav-badge-warn"),
                "fail" => add_css(lbl, "strata-nav-badge-fail"),
                _ => {}
            }
            set_visible(lbl, true);
        }
        None => set_visible(lbl, false),
    }
}

// ── Status Feedback & Async Workers (Zero GTK Main-Thread Blocking) ─────────

fn summarize_status_message(msg: &str) -> (String, bool) {
    let mut lines = msg
        .lines()
        .map(|l| l.trim_matches('\r').trim())
        .filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or("").to_string();
    let is_multiline = lines.next().is_some();
    (first, is_multiline)
}

pub(crate) fn set_status_with_log(
    ctx: &UiContext,
    ok: bool,
    msg: &str,
    append_full_to_log: bool,
) {
    let (lbl, tv, strip, strip_ico, strip_lbl) = {
        let st = ctx.state.borrow();
        (
            st.console_lbl,
            st.console_log_tv,
            st.status_strip,
            st.status_strip_icon,
            st.status_strip_lbl,
        )
    };
    let (headline, is_multiline) = summarize_status_message(msg);
    let strip_msg = if is_multiline {
        format!("{} — see Operation Output Log for details", headline)
    } else {
        headline.clone()
    };

    label_set_text(lbl, &headline);
    label_set_text(strip_lbl, &strip_msg);
    if ok {
        remove_css(strip, "strata-status-fail");
        add_css(strip, "strata-status-ok");
        let ico = cstr("emblem-ok-symbolic");
        unsafe { gtk_image_set_from_icon_name(strip_ico, ico.as_ptr()) };
    } else {
        remove_css(strip, "strata-status-ok");
        add_css(strip, "strata-status-fail");
        let ico = cstr("dialog-error-symbolic");
        unsafe { gtk_image_set_from_icon_name(strip_ico, ico.as_ptr()) };
    }
    set_visible(strip, true);
    if append_full_to_log {
        text_view_append_line(tv, msg);
    } else if !headline.is_empty() {
        text_view_append_line(tv, &format!(":: {}", headline));
    }
    if !ok && is_multiline {
        set_console_log_expanded(ctx, true);
    }
}

pub(crate) fn set_status(ctx: &UiContext, ok: bool, msg: &str) {
    set_status_with_log(ctx, ok, msg, true);
}

/// Executes any manifest-mutating closure off the GTK main thread so privileged
/// `pkexec strata-priv-helper` prompts or disk fsyncs never freeze the UI.
pub(crate) fn run_async_save<F>(ctx: &UiContext, clear_entry: Option<Widget>, op: F)
where
    F: FnOnce() -> Result<SaveOutcome, StateError> + Send + 'static,
{
    let tx = ctx.state.borrow().async_tx.clone();
    let entry_addr = clear_entry.map(|w| w.to_addr());
    label_set_text(ctx.state.borrow().console_lbl, "Applying change...");
    std::thread::spawn(move || {
        let res = op();
        let _ = tx.send(AsyncMsg::SaveDone {
            res,
            clear_entry: entry_addr,
        });
    });
}

/// Executes any potentially blocking backend action (theme sync, snapshots, password
/// hashing/elevation, dry-run staging) off the GTK main thread.
pub(crate) fn run_async_action<F>(
    ctx: &UiContext,
    pending_label: &str,
    apply_palette: Option<String>,
    refresh_pages: bool,
    clear_entries: Vec<Widget>,
    op: F,
) where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let tx = ctx.state.borrow().async_tx.clone();
    let clear_addrs: Vec<usize> = clear_entries.into_iter().map(|w| w.to_addr()).collect();
    label_set_text(ctx.state.borrow().console_lbl, pending_label);
    std::thread::spawn(move || {
        let (ok, message) = match op() {
            Ok(m) => (true, m),
            Err(e) => (false, e),
        };
        let _ = tx.send(AsyncMsg::ActionDone {
            ok,
            message,
            apply_palette,
            refresh_pages,
            clear_entries: clear_addrs,
        });
    });
}

pub(crate) fn trigger_async_diagnostics(
    ctx: &UiContext,
    audit_mode: bool,
    strict_mode: bool,
    fix_mode: bool,
    status_override: Option<&str>,
) {
    let (cfg, tx) = {
        let mut st = ctx.state.borrow_mut();
        if st.diag.loading {
            return;
        }
        st.diag.loading = true;
        label_set_text(st.console_lbl, "Running system diagnostics...");
        (st.cfg.clone(), st.async_tx.clone())
    };
    let status_owned = status_override.map(|s| s.to_string());
    std::thread::spawn(move || {
        let report = run_diagnostics(&cfg, strict_mode, fix_mode);
        let msg = if let Some(ov) = status_owned {
            Some(ov)
        } else if fix_mode {
            Some(if report.fixed_actions.is_empty() {
                "Auto-remediation checked: no fixable drift found.".into()
            } else {
                format!("Auto-remediated: {}", report.fixed_actions.join("; "))
            })
        } else if audit_mode {
            Some(format!(
                "Strict audit complete: {} passed, {} warnings, {} failed.",
                report.ok_count, report.warn_count, report.fail_count
            ))
        } else {
            None
        };
        let _ = tx.send(AsyncMsg::DiagnosticsReady {
            report,
            status_msg: msg,
            refresh_state: fix_mode,
        });
    });
}

pub(crate) fn trigger_async_preflight(ctx: &UiContext, status_msg: Option<&str>) {
    let (cfg, tx) = {
        let mut st = ctx.state.borrow_mut();
        if st.installer.loading {
            return;
        }
        st.installer.loading = true;
        label_set_text(st.console_lbl, "Scanning hardware and block storage...");
        (st.cfg.clone(), st.async_tx.clone())
    };
    let msg_owned = status_msg.map(|s| s.to_string());
    std::thread::spawn(move || {
        let report = run_preflight(&cfg);
        let _ = tx.send(AsyncMsg::PreflightReady {
            report,
            status_msg: msg_owned,
        });
    });
}

pub(crate) fn trigger_async_package_search(ctx: &UiContext, query: String) {
    let trimmed = query.trim().to_string();
    if let Err(err) = build_search_nix_expr(&trimmed, 30) {
        {
            let mut st = ctx.state.borrow_mut();
            st.packages.last_search_query = trimmed;
            st.packages.last_search_hits.clear();
            st.packages.last_search_error = Some(err.clone());
        }
        set_status(ctx, false, &err);
        if ctx.state.borrow().active_page == "packages" {
            pages_state::refresh_packages(ctx);
        }
        return;
    }

    let (cfg, tx, seq, search_btn, status_lbl) = {
        let mut st = ctx.state.borrow_mut();
        st.packages.search_seq = st.packages.search_seq.wrapping_add(1);
        let seq = st.packages.search_seq;
        st.packages.search_loading = true;
        st.packages.last_search_query = trimmed.clone();
        st.packages.last_search_error = None;
        label_set_text(
            st.console_lbl,
            &format!("Searching locked nixpkgs for '{}'...", trimmed),
        );
        (
            st.cfg.clone(),
            st.async_tx.clone(),
            seq,
            st.packages.nix_search_btn,
            st.packages.nix_search_status_lbl,
        )
    };
    if !search_btn.is_null() {
        set_sensitive(search_btn, false);
    }
    if !status_lbl.is_null() {
        label_set_text(
            status_lbl,
            &format!("Searching locked nixpkgs for '{}'...", trimmed),
        );
    }

    let query_bg = trimmed.clone();
    std::thread::spawn(move || {
        let result = search_nixpkgs(&cfg, &query_bg, 30);
        let _ = tx.send(AsyncMsg::PackageSearchReady {
            seq,
            query: query_bg,
            result,
        });
    });
}

pub(crate) fn trigger_async_package_verify(ctx: &UiContext) {
    let (cfg, pkgs, already_loading) = {
        let st = ctx.state.borrow();
        let doc = load_or_default_manifest(&st.cfg);
        (
            st.cfg.clone(),
            list_packages(&doc),
            st.packages.verify_loading,
        )
    };
    if already_loading {
        return;
    }
    if pkgs.is_empty() {
        ctx.state.borrow_mut().packages.verify_cache.clear();
        set_status(ctx, true, "No declared extraPackages to verify.");
        if ctx.state.borrow().active_page == "packages" {
            pages_state::refresh_packages(ctx);
        }
        return;
    }

    let (tx, seq, verify_btn) = {
        let mut st = ctx.state.borrow_mut();
        st.packages.verify_seq = st.packages.verify_seq.wrapping_add(1);
        let seq = st.packages.verify_seq;
        st.packages.verify_loading = true;
        label_set_text(
            st.console_lbl,
            &format!("Verifying {} declared package attribute(s)...", pkgs.len()),
        );
        (st.async_tx.clone(), seq, st.packages.verify_btn)
    };
    if !verify_btn.is_null() {
        set_sensitive(verify_btn, false);
    }
    if ctx.state.borrow().active_page == "packages" {
        pages_state::refresh_packages(ctx);
    }

    std::thread::spawn(move || {
        let result = verify_declared_packages(&cfg, &pkgs);
        let _ = tx.send(AsyncMsg::PackageVerifyReady { seq, result });
    });
}

pub(crate) fn set_console_log_expanded(ctx: &UiContext, expanded: bool) {
    let (paned, panel, log_sw, clear_btn, toggle_btn, toggle_lbl, saved_h, was_expanded) = {
        let st = ctx.state.borrow();
        (
            st.workspace_paned,
            st.console_panel,
            st.console_log_sw,
            st.console_clear_btn,
            st.console_log_toggle_btn,
            st.console_log_toggle_lbl,
            st.console_saved_height,
            st.console_log_expanded,
        )
    };
    if paned.is_null() {
        return;
    }
    if expanded {
        let target_h = saved_h.clamp(96, 460);
        {
            let mut st = ctx.state.borrow_mut();
            st.console_visible = true;
            st.console_log_expanded = true;
            st.console_saved_height = target_h;
        }
        set_visible(panel, true);
        set_visible(log_sw, true);
        set_visible(clear_btn, true);
        label_set_text(toggle_lbl, "Operation Output Log ▾");
        add_css(toggle_btn, "strata-chip-active");

        let paned_h = unsafe { gtk_widget_get_height(paned) };
        if paned_h > 220 {
            let max_h = (paned_h - 220).max(96).min(460);
            let clamped = target_h.clamp(96, max_h);
            unsafe { gtk_paned_set_position(paned, (paned_h - clamped).max(220)) };
        } else {
            unsafe { gtk_paned_set_position(paned, -1) };
        }
    } else {
        if was_expanded {
            let paned_h = unsafe { gtk_widget_get_height(paned) };
            let pos = unsafe { gtk_paned_get_position(paned) };
            if paned_h > 0 && pos > 0 && paned_h - pos >= 96 {
                ctx.state.borrow_mut().console_saved_height = (paned_h - pos).clamp(96, 460);
            }
        }
        ctx.state.borrow_mut().console_log_expanded = false;
        set_visible(log_sw, false);
        set_visible(clear_btn, false);
        label_set_text(toggle_lbl, "Operation Output Log ▸");
        remove_css(toggle_btn, "strata-chip-active");
        unsafe { gtk_paned_set_position(paned, -1) };
    }
}

pub(crate) fn set_console_panel_visible(ctx: &UiContext, visible: bool) {
    let (paned, panel, was_vis, log_expanded) = {
        let st = ctx.state.borrow();
        (
            st.workspace_paned,
            st.console_panel,
            st.console_visible,
            st.console_log_expanded,
        )
    };
    if paned.is_null() {
        return;
    }
    if !visible {
        if was_vis && log_expanded {
            let paned_h = unsafe { gtk_widget_get_height(paned) };
            let pos = unsafe { gtk_paned_get_position(paned) };
            if paned_h > 0 && pos > 0 && paned_h - pos >= 96 {
                ctx.state.borrow_mut().console_saved_height = (paned_h - pos).clamp(96, 460);
            }
        }
        ctx.state.borrow_mut().console_visible = false;
        set_visible(panel, false);
        unsafe { gtk_paned_set_position(paned, -1) };
    } else {
        ctx.state.borrow_mut().console_visible = true;
        set_visible(panel, true);
        set_console_log_expanded(ctx, log_expanded);
    }
}

fn sync_console_paned(ctx: &UiContext) {
    let (paned, log_sw, clear_btn, toggle_btn, toggle_lbl, visible, expanded, saved_h) = {
        let st = ctx.state.borrow();
        (
            st.workspace_paned,
            st.console_log_sw,
            st.console_clear_btn,
            st.console_log_toggle_btn,
            st.console_log_toggle_lbl,
            st.console_visible,
            st.console_log_expanded,
            st.console_saved_height,
        )
    };
    if !visible || paned.is_null() {
        return;
    }
    let paned_h = unsafe { gtk_widget_get_height(paned) };
    if paned_h <= 0 {
        return;
    }
    let pos = unsafe { gtk_paned_get_position(paned) };
    if expanded {
        if pos < 0 && paned_h > 220 {
            let max_h = (paned_h - 220).max(96).min(460);
            let target = saved_h.clamp(96, max_h);
            unsafe { gtk_paned_set_position(paned, (paned_h - target).max(220)) };
        } else if pos > 0 && pos < paned_h {
            let h = paned_h - pos;
            if h >= 96 && (h - saved_h).abs() >= 2 {
                ctx.state.borrow_mut().console_saved_height = h.clamp(96, 460);
            }
        }
    } else if pos > 0 && pos < paned_h {
        let h = paned_h - pos;
        if h > 76 {
            {
                let mut st = ctx.state.borrow_mut();
                st.console_saved_height = h.clamp(96, 460);
                st.console_log_expanded = true;
            }
            set_visible(log_sw, true);
            set_visible(clear_btn, true);
            label_set_text(toggle_lbl, "Operation Output Log ▾");
            add_css(toggle_btn, "strata-chip-active");
        }
    }
}

pub(crate) fn spawn_background_task<F>(ctx: &UiContext, title: &str, task: F)
where
    F: FnOnce(mpsc::Sender<WorkerMsg>) + Send + 'static,
{
    {
        let mut st = ctx.state.borrow_mut();
        if st.worker_busy {
            label_set_text(st.console_lbl, "An operation is already running. Please wait.");
            return;
        }
        let (tx, rx) = mpsc::channel();
        st.worker_busy = true;
        st.worker_streamed_lines = false;
        st.worker_rx = Some(rx);
        unsafe {
            gtk_widget_set_visible(st.console_spinner, 1);
            gtk_widget_set_visible(st.console_progress, 1);
            gtk_spinner_start(st.console_spinner);
            gtk_progress_bar_set_fraction(st.console_progress, 0.04);
            let t = cstr(title);
            gtk_progress_bar_set_text(st.console_progress, t.as_ptr());
        }
        label_set_text(st.console_lbl, title);
        label_set_text(st.sidebar_worker_lbl, "Console: Running...");
        text_view_set_text(st.console_log_tv, &format!(":: {}\n", title));
        std::thread::spawn(move || task(tx));
    }
    set_console_log_expanded(ctx, true);
}

fn poll_workers(ctx: &UiContext) {
    sync_responsive_layout(ctx);
    sync_console_paned(ctx);

    // 1. Drain fast/non-console async results
    let async_msgs: Vec<AsyncMsg> = {
        let st = ctx.state.borrow();
        let mut out = Vec::new();
        while let Ok(m) = st.async_rx.try_recv() {
            out.push(m);
        }
        out
    };

    for msg in async_msgs {
        match msg {
            AsyncMsg::SaveDone { res, clear_entry } => match res {
                Ok(out) => {
                    if let Some(addr) = clear_entry {
                        if addr != 0 {
                            set_editable_text(Widget::from_addr(addr), "");
                        }
                    }
                    set_status(ctx, true, &out.message);
                    mark_all_dirty_and_refresh_active(ctx);
                }
                Err(err) => {
                    set_status(ctx, false, &err.to_string());
                    mark_all_dirty_and_refresh_active(ctx);
                }
            },
            AsyncMsg::ActionDone {
                ok,
                message,
                apply_palette,
                refresh_pages,
                clear_entries,
            } => {
                if ok {
                    if let Some(pal) = apply_palette {
                        let prov = ctx.state.borrow().css_provider;
                        apply_palette_css(prov, &pal);
                    }
                    for addr in clear_entries {
                        if addr != 0 {
                            set_editable_text(Widget::from_addr(addr), "");
                        }
                    }
                }
                set_status(ctx, ok, &message);
                if refresh_pages {
                    mark_all_dirty_and_refresh_active(ctx);
                } else {
                    refresh_shell_chrome(ctx);
                }
            }
            AsyncMsg::DiagnosticsReady {
                report,
                status_msg,
                refresh_state,
            } => {
                {
                    let mut st = ctx.state.borrow_mut();
                    st.diag.loading = false;
                    st.diag.last_report = Some(report.clone());
                }
                let badge = if report.fail_count > 0 {
                    Some((format!("{}!", report.fail_count), "fail"))
                } else if report.warn_count > 0 {
                    Some((format!("{}", report.warn_count), "warn"))
                } else {
                    None
                };
                set_nav_badge(ctx, "diagnostics", badge);
                pages_system::render_diagnostics_report(ctx, &report);
                if let Some(m) = status_msg {
                    set_status(ctx, report.healthy, &m);
                } else {
                    label_set_text(
                        ctx.state.borrow().console_lbl,
                        &format!(
                            "Diagnostics: {} ok · {} warn · {} fail",
                            report.ok_count, report.warn_count, report.fail_count
                        ),
                    );
                }
                if refresh_state {
                    mark_all_dirty(ctx);
                    refresh_shell_chrome(ctx);
                }
            }
            AsyncMsg::PreflightReady { report, status_msg } => {
                ctx.state.borrow_mut().installer.loading = false;
                pages_ops::render_installer_preflight(ctx, &report);
                if let Some(m) = status_msg {
                    set_status(ctx, true, &m);
                } else {
                    label_set_text(
                        ctx.state.borrow().console_lbl,
                        &format!(
                            "Preflight ready: {} disk(s) · {}",
                            report.disks.len(),
                            report.resource_profile.summary
                        ),
                    );
                }
            }
            AsyncMsg::PackageSearchReady { seq, query, result } => {
                let (stale, search_btn, active_page, console_lbl) = {
                    let mut st = ctx.state.borrow_mut();
                    if st.packages.search_seq != seq {
                        (true, Widget::NULL, String::new(), Widget::NULL)
                    } else {
                        st.packages.search_loading = false;
                        match &result {
                            Ok(hits) => {
                                st.packages.last_search_hits = hits.clone();
                                st.packages.last_search_error = None;
                            }
                            Err(err) => {
                                st.packages.last_search_hits.clear();
                                st.packages.last_search_error = Some(err.clone());
                            }
                        }
                        (
                            false,
                            st.packages.nix_search_btn,
                            st.active_page.clone(),
                            st.console_lbl,
                        )
                    }
                };
                if stale {
                    continue;
                }
                if !search_btn.is_null() {
                    set_sensitive(search_btn, true);
                }
                match result {
                    Ok(hits) => {
                        label_set_text(
                            console_lbl,
                            &format!("Nixpkgs search '{}': {} result(s)", query, hits.len()),
                        );
                    }
                    Err(err) => {
                        set_status(ctx, false, &err);
                    }
                }
                if active_page == "packages" {
                    pages_state::refresh_packages(ctx);
                } else {
                    ctx.state
                        .borrow_mut()
                        .dirty_pages
                        .insert("packages".to_string());
                }
            }
            AsyncMsg::PackageVerifyReady { seq, result } => {
                let (stale, verify_btn, active_page) = {
                    let mut st = ctx.state.borrow_mut();
                    if st.packages.verify_seq != seq {
                        (true, Widget::NULL, String::new())
                    } else {
                        st.packages.verify_loading = false;
                        if let Ok(ref infos) = result {
                            st.packages.verify_cache.clear();
                            for info in infos {
                                st.packages
                                    .verify_cache
                                    .insert(info.attr.clone(), info.clone());
                            }
                        }
                        (false, st.packages.verify_btn, st.active_page.clone())
                    }
                };
                if stale {
                    continue;
                }
                if !verify_btn.is_null() {
                    set_sensitive(verify_btn, true);
                }
                match result {
                    Ok(infos) => {
                        let total = infos.len();
                        let issues = infos.iter().filter(|i| i.status.is_issue()).count();
                        let unfree = infos
                            .iter()
                            .filter(|i| i.status == VerifyStatus::Verified && i.unfree)
                            .count();
                        if issues == 0 {
                            set_status(
                                ctx,
                                true,
                                &format!(
                                    "Verified all {} declared package attribute(s) against locked nixpkgs{}.",
                                    total,
                                    if unfree > 0 {
                                        format!(" ({} unfree)", unfree)
                                    } else {
                                        String::new()
                                    }
                                ),
                            );
                        } else {
                            set_status(
                                ctx,
                                false,
                                &format!(
                                    "Package verification found {} issue(s) across {} attribute(s) — review badges below.",
                                    issues, total
                                ),
                            );
                        }
                    }
                    Err(err) => {
                        set_status(ctx, false, &err);
                    }
                }
                if active_page == "packages" {
                    pages_state::refresh_packages(ctx);
                } else {
                    ctx.state
                        .borrow_mut()
                        .dirty_pages
                        .insert("packages".to_string());
                }
            }
        }
    }

    // 2. Drain heavy console operation worker messages
    let (msgs, disconnected) = {
        let mut st = ctx.state.borrow_mut();
        let Some(rx) = st.worker_rx.as_ref() else {
            return;
        };
        let mut collected = Vec::new();
        let mut disc = false;
        loop {
            match rx.try_recv() {
                Ok(m) => collected.push(m),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disc = true;
                    break;
                }
            }
        }
        let finished = collected
            .iter()
            .any(|m| matches!(m, WorkerMsg::Finished { .. } | WorkerMsg::PreviewReady(_)));
        if finished || disc {
            st.worker_busy = false;
            st.worker_rx = None;
        }
        (collected, disc && !finished)
    };

    if disconnected {
        let (spinner, pbar, sb_lbl) = {
            let st = ctx.state.borrow();
            (st.console_spinner, st.console_progress, st.sidebar_worker_lbl)
        };
        unsafe {
            gtk_spinner_stop(spinner);
            gtk_widget_set_visible(spinner, 0);
            gtk_progress_bar_set_fraction(pbar, 0.0);
            gtk_widget_set_visible(pbar, 0);
        }
        label_set_text(sb_lbl, "Console: Interrupted");
        set_status(ctx, false, "Background operation terminated unexpectedly.");
        return;
    }

    let mut log_batch = String::new();
    for m in msgs {
        match m {
            WorkerMsg::Progress(ev) => {
                let (pbar, lbl, sb_lbl) = {
                    let st = ctx.state.borrow();
                    (st.console_progress, st.console_lbl, st.sidebar_worker_lbl)
                };
                let pct = ev.percent.min(100);
                let frac = (pct as f64) / 100.0;
                let bar_txt = cstr(&format!("{}% · {}", pct, ev.phase));
                unsafe {
                    gtk_progress_bar_set_fraction(pbar, frac);
                    gtk_progress_bar_set_text(pbar, bar_txt.as_ptr());
                }
                label_set_text(lbl, &format!("{}: {}", ev.phase, ev.detail));
                label_set_text(sb_lbl, &format!("Console: {}%", pct));
                if let Some(line) = ev.log_line {
                    ctx.state.borrow_mut().worker_streamed_lines = true;
                    log_batch.push_str(&line);
                    if !line.ends_with('\n') {
                        log_batch.push('\n');
                    }
                }
            }
            WorkerMsg::PreviewReady(preview) => {
                let (spinner, pbar, sb_lbl, win, cfg) = {
                    let st = ctx.state.borrow();
                    (
                        st.console_spinner,
                        st.console_progress,
                        st.sidebar_worker_lbl,
                        st.window,
                        st.cfg.clone(),
                    )
                };
                unsafe {
                    gtk_spinner_stop(spinner);
                    gtk_widget_set_visible(spinner, 0);
                    gtk_progress_bar_set_fraction(pbar, 1.0);
                    gtk_widget_set_visible(pbar, 0);
                }
                label_set_text(sb_lbl, "Console: Awaiting confirm");
                let p_confirm = preview.clone();
                let p_cancel = preview.clone();
                let ctx_yes = ctx.clone();
                let ctx_no = ctx.clone();
                let diff_text = format!(
                    "Flake: {}\nAction: {}\nStore Path: {}\n\nClosure Diff:\n{}",
                    preview.flake_ref,
                    preview.action,
                    preview.store_path.display(),
                    preview.closure_diff
                );
                show_confirm_modal(
                    win,
                    "Confirm System Activation",
                    &format!("Activate built StrataOS generation ({})?", preview.action),
                    Some(&diff_text),
                    &format!("Activate ({})", preview.action),
                    false,
                    move || {
                        let c = cfg.clone();
                        let p = p_confirm.clone();
                        spawn_background_task(
                            &ctx_yes,
                            "Activating system generation...",
                            move |tx| {
                                let res = activate_closure(&c, &p, &mut |ev| {
                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                });
                                let _ = tx.send(match res {
                                    Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                                    Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                                });
                            },
                        );
                    },
                    move || {
                        cancel_closure_preview(&p_cancel);
                        label_set_text(ctx_no.state.borrow().sidebar_worker_lbl, "Console: Idle");
                        set_status(
                            &ctx_no,
                            true,
                            "System activation cancelled (built preview link cleaned).",
                        );
                    },
                );
            }
            WorkerMsg::Finished { ok, summary } => {
                if !log_batch.is_empty() {
                    let tv = ctx.state.borrow().console_log_tv;
                    text_view_append_chunk_bounded(tv, &log_batch, 600);
                    log_batch.clear();
                }
                let (spinner, pbar, sb_lbl, had_streamed) = {
                    let mut st = ctx.state.borrow_mut();
                    let streamed = st.worker_streamed_lines;
                    st.worker_streamed_lines = false;
                    (
                        st.console_spinner,
                        st.console_progress,
                        st.sidebar_worker_lbl,
                        streamed,
                    )
                };
                unsafe {
                    gtk_spinner_stop(spinner);
                    gtk_widget_set_visible(spinner, 0);
                    gtk_progress_bar_set_fraction(pbar, if ok { 1.0 } else { 0.0 });
                    gtk_widget_set_visible(pbar, 0);
                }
                label_set_text(sb_lbl, if ok { "Console: OK" } else { "Console: Error" });
                set_status_with_log(ctx, ok, &summary, !had_streamed);
                mark_all_dirty_and_refresh_active(ctx);
            }
        }
    }
    if !log_batch.is_empty() {
        let tv = ctx.state.borrow().console_log_tv;
        text_view_append_chunk_bounded(tv, &log_batch, 600);
    }
}

#[cfg(test)]
mod tests {
    use super::summarize_status_message;

    #[test]
    fn test_summarize_status_message() {
        assert_eq!(
            summarize_status_message("Manifest updated."),
            ("Manifest updated.".to_string(), false)
        );
        assert_eq!(
            summarize_status_message(
                "Activate System exited with status code 4\nline 1\nline 2"
            ),
            ("Activate System exited with status code 4".to_string(), true)
        );
        assert_eq!(
            summarize_status_message("first line\r\nsecond line\r\n"),
            ("first line".to_string(), true)
        );
        assert_eq!(
            summarize_status_message("\n\n  headline only  \n\n"),
            ("headline only".to_string(), false)
        );
        assert_eq!(
            summarize_status_message("\n\n  first non-empty  \n  second non-empty\n"),
            ("first non-empty".to_string(), true)
        );
    }
}
