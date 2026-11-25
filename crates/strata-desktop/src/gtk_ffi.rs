//! Safe Ergonomic Rust Wrappers around GTK 4, GIO, GObject, and GLib C APIs.
//! Links directly against system `libgtk-4`, `libgio-2.0`, `libgobject-2.0`, and `libglib-2.0`
//! with zero external Rust crates.

#![allow(non_camel_case_types)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_uint, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::rc::Rc;

/// Opaque, type-safe handle to a `GtkWidget*` (ABI-identical to `*mut c_void`).
/// Prevents accidentally passing non-widget GObjects (`GtkCssProvider`, `GApplication`,
/// `GtkTextBuffer`, etc.) into widget C APIs.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widget(*mut c_void);

impl Default for Widget {
    #[inline]
    fn default() -> Self {
        Self::NULL
    }
}

impl Widget {
    pub const NULL: Self = Self(ptr::null_mut());

    #[inline]
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }

    #[inline]
    pub fn as_ptr(self) -> *mut c_void {
        self.0
    }

    #[inline]
    pub fn to_addr(self) -> usize {
        self.0 as usize
    }

    #[inline]
    pub fn from_addr(addr: usize) -> Self {
        Self(addr as *mut c_void)
    }
}

pub const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
pub const GTK_ORIENTATION_VERTICAL: c_int = 1;

pub const GTK_ALIGN_FILL: c_int = 0;
pub const GTK_ALIGN_START: c_int = 1;
pub const GTK_ALIGN_END: c_int = 2;
pub const GTK_ALIGN_CENTER: c_int = 3;

pub const GTK_POLICY_AUTOMATIC: c_int = 1;
pub const GTK_POLICY_NEVER: c_int = 2;

pub const GTK_WRAP_WORD_CHAR: c_int = 3;
pub const PANGO_WRAP_WORD_CHAR: c_int = 2;

pub const GTK_STACK_TRANSITION_TYPE_CROSSFADE: c_int = 1;
pub const GTK_SELECTION_NONE: c_int = 0;

pub const PANGO_ELLIPSIZE_END: c_int = 3;

pub const G_APPLICATION_NON_UNIQUE: c_int = 1 << 5;
pub const GTK_STYLE_PROVIDER_PRIORITY_USER: c_uint = 800;

pub const GDK_CONTROL_MASK: c_uint = 1 << 2;
pub const GDK_KEY_J_LOWER: c_uint = 0x006a;
pub const GDK_KEY_J_UPPER: c_uint = 0x004a;
pub const GDK_KEY_K_LOWER: c_uint = 0x006b;
pub const GDK_KEY_K_UPPER: c_uint = 0x004b;
pub const GDK_KEY_ESCAPE: c_uint = 0xff1b;

#[repr(C)]
pub struct GtkTextIter {
    _opaque: [u64; 16],
}

impl Default for GtkTextIter {
    fn default() -> Self {
        Self { _opaque: [0u64; 16] }
    }
}

#[link(name = "gtk-4")]
extern "C" {
    pub fn gtk_init_check() -> c_int;
    pub fn gtk_application_new(application_id: *const c_char, flags: c_int) -> *mut c_void;
    pub fn gtk_application_window_new(app: *mut c_void) -> Widget;
    pub fn gtk_window_new() -> Widget;
    pub fn gtk_window_set_title(window: Widget, title: *const c_char);
    pub fn gtk_window_set_default_size(window: Widget, width: c_int, height: c_int);
    pub fn gtk_window_set_child(window: Widget, child: Widget);
    pub fn gtk_window_set_titlebar(window: Widget, titlebar: Widget);
    pub fn gtk_window_set_modal(window: Widget, modal: c_int);
    pub fn gtk_window_set_transient_for(window: Widget, parent: Widget);
    pub fn gtk_window_set_icon_name(window: Widget, name: *const c_char);
    pub fn gtk_window_present(window: Widget);
    pub fn gtk_window_destroy(window: Widget);

    pub fn gtk_header_bar_new() -> Widget;
    pub fn gtk_header_bar_pack_start(bar: Widget, child: Widget);
    pub fn gtk_header_bar_pack_end(bar: Widget, child: Widget);
    pub fn gtk_header_bar_set_title_widget(bar: Widget, title_widget: Widget);
    pub fn gtk_header_bar_set_show_title_buttons(bar: Widget, setting: c_int);

    pub fn gtk_box_new(orientation: c_int, spacing: c_int) -> Widget;
    pub fn gtk_box_append(box_w: Widget, child: Widget);
    pub fn gtk_box_remove(box_w: Widget, child: Widget);
    pub fn gtk_box_set_homogeneous(box_w: Widget, homogeneous: c_int);

    pub fn gtk_grid_new() -> Widget;
    pub fn gtk_grid_attach(
        grid: Widget,
        child: Widget,
        column: c_int,
        row: c_int,
        width: c_int,
        height: c_int,
    );
    pub fn gtk_grid_set_row_spacing(grid: Widget, spacing: c_uint);
    pub fn gtk_grid_set_column_spacing(grid: Widget, spacing: c_uint);
    pub fn gtk_grid_set_column_homogeneous(grid: Widget, homogeneous: c_int);

    pub fn gtk_paned_new(orientation: c_int) -> Widget;
    pub fn gtk_paned_set_start_child(paned: Widget, child: Widget);
    pub fn gtk_paned_set_end_child(paned: Widget, child: Widget);
    pub fn gtk_paned_set_position(paned: Widget, position: c_int);
    pub fn gtk_paned_get_position(paned: Widget) -> c_int;
    pub fn gtk_paned_set_resize_start_child(paned: Widget, resize: c_int);
    pub fn gtk_paned_set_shrink_start_child(paned: Widget, shrink: c_int);
    pub fn gtk_paned_set_resize_end_child(paned: Widget, resize: c_int);
    pub fn gtk_paned_set_shrink_end_child(paned: Widget, shrink: c_int);
    pub fn gtk_paned_set_wide_handle(paned: Widget, wide: c_int);
    pub fn gtk_orientable_set_orientation(orientable: Widget, orientation: c_int);

    pub fn gtk_flow_box_new() -> Widget;
    pub fn gtk_flow_box_append(box_w: Widget, child: Widget);
    pub fn gtk_flow_box_set_selection_mode(box_w: Widget, mode: c_int);
    pub fn gtk_flow_box_set_column_spacing(box_w: Widget, spacing: c_uint);
    pub fn gtk_flow_box_set_row_spacing(box_w: Widget, spacing: c_uint);
    pub fn gtk_flow_box_set_homogeneous(box_w: Widget, homogeneous: c_int);

    pub fn gtk_stack_new() -> Widget;
    pub fn gtk_stack_add_titled(
        stack: Widget,
        child: Widget,
        name: *const c_char,
        title: *const c_char,
    ) -> *mut c_void;
    pub fn gtk_stack_set_visible_child_name(stack: Widget, name: *const c_char);
    pub fn gtk_stack_set_transition_type(stack: Widget, transition: c_int);
    pub fn gtk_stack_set_transition_duration(stack: Widget, duration: c_uint);
    pub fn gtk_stack_set_hhomogeneous(stack: Widget, hhomogeneous: c_int);
    pub fn gtk_stack_set_vhomogeneous(stack: Widget, vhomogeneous: c_int);

    pub fn gtk_notebook_new() -> Widget;
    pub fn gtk_notebook_append_page(notebook: Widget, child: Widget, tab_label: Widget) -> c_int;

    pub fn gtk_scrolled_window_new() -> Widget;
    pub fn gtk_scrolled_window_set_child(sw: Widget, child: Widget);
    pub fn gtk_scrolled_window_set_policy(sw: Widget, hpolicy: c_int, vpolicy: c_int);
    pub fn gtk_scrolled_window_set_min_content_height(sw: Widget, height: c_int);
    pub fn gtk_scrolled_window_set_propagate_natural_height(sw: Widget, propagate: c_int);

    pub fn gtk_expander_new(label: *const c_char) -> Widget;
    pub fn gtk_expander_set_child(expander: Widget, child: Widget);
    pub fn gtk_expander_set_expanded(expander: Widget, expanded: c_int);
    pub fn gtk_separator_new(orientation: c_int) -> Widget;

    pub fn gtk_label_new(str_ptr: *const c_char) -> Widget;
    pub fn gtk_label_set_text(label: Widget, str_ptr: *const c_char);
    pub fn gtk_label_set_markup(label: Widget, str_ptr: *const c_char);
    pub fn gtk_label_set_xalign(label: Widget, xalign: f32);
    pub fn gtk_label_set_wrap(label: Widget, wrap: c_int);
    pub fn gtk_label_set_wrap_mode(label: Widget, wrap_mode: c_int);
    pub fn gtk_label_set_ellipsize(label: Widget, mode: c_int);
    pub fn gtk_label_set_single_line_mode(label: Widget, single_line_mode: c_int);
    pub fn gtk_label_set_lines(label: Widget, lines: c_int);

    pub fn gtk_button_new() -> Widget;
    pub fn gtk_button_new_with_label(label: *const c_char) -> Widget;
    pub fn gtk_button_set_child(button: Widget, child: Widget);
    pub fn gtk_image_new_from_icon_name(icon_name: *const c_char) -> Widget;
    pub fn gtk_image_set_pixel_size(image: Widget, pixel_size: c_int);
    pub fn gtk_image_set_from_icon_name(image: Widget, icon_name: *const c_char);

    pub fn gtk_switch_new() -> Widget;
    pub fn gtk_switch_set_active(sw: Widget, is_active: c_int);
    pub fn gtk_switch_get_active(sw: Widget) -> c_int;

    pub fn gtk_check_button_new() -> Widget;
    pub fn gtk_check_button_set_child(button: Widget, child: Widget);
    pub fn gtk_check_button_set_active(button: Widget, setting: c_int);
    pub fn gtk_check_button_get_active(button: Widget) -> c_int;

    pub fn gtk_entry_new() -> Widget;
    pub fn gtk_entry_set_placeholder_text(entry: Widget, text: *const c_char);
    pub fn gtk_password_entry_new() -> Widget;
    pub fn gtk_password_entry_set_show_peek_icon(entry: Widget, show_peek_icon: c_int);
    pub fn gtk_editable_set_width_chars(editable: Widget, n_chars: c_int);
    pub fn gtk_editable_get_text(editable: Widget) -> *const c_char;
    pub fn gtk_editable_set_text(editable: Widget, text: *const c_char);

    pub fn gtk_drop_down_new_from_strings(strings: *const *const c_char) -> Widget;
    pub fn gtk_drop_down_set_selected(self_w: Widget, position: c_uint);
    pub fn gtk_drop_down_get_selected(self_w: Widget) -> c_uint;

    pub fn gtk_spin_button_new_with_range(min: c_double, max: c_double, step: c_double) -> Widget;
    pub fn gtk_spin_button_set_value(spin: Widget, value: c_double);
    pub fn gtk_spin_button_get_value_as_int(spin: Widget) -> c_int;

    pub fn gtk_progress_bar_new() -> Widget;
    pub fn gtk_progress_bar_set_fraction(pbar: Widget, fraction: c_double);
    pub fn gtk_progress_bar_set_text(pbar: Widget, text: *const c_char);
    pub fn gtk_progress_bar_set_show_text(pbar: Widget, show_text: c_int);

    pub fn gtk_spinner_new() -> Widget;
    pub fn gtk_spinner_start(spinner: Widget);
    pub fn gtk_spinner_stop(spinner: Widget);

    pub fn gtk_text_view_new() -> Widget;
    pub fn gtk_text_view_get_buffer(text_view: Widget) -> *mut c_void;
    pub fn gtk_text_view_set_editable(text_view: Widget, setting: c_int);
    pub fn gtk_text_view_set_cursor_visible(text_view: Widget, setting: c_int);
    pub fn gtk_text_view_set_monospace(text_view: Widget, monospace: c_int);
    pub fn gtk_text_view_set_wrap_mode(text_view: Widget, wrap_mode: c_int);
    pub fn gtk_text_view_set_left_margin(text_view: Widget, margin: c_int);
    pub fn gtk_text_view_set_right_margin(text_view: Widget, margin: c_int);
    pub fn gtk_text_view_set_top_margin(text_view: Widget, margin: c_int);
    pub fn gtk_text_view_set_bottom_margin(text_view: Widget, margin: c_int);
    pub fn gtk_text_view_scroll_mark_onscreen(text_view: Widget, mark: *mut c_void);

    pub fn gtk_text_buffer_set_text(buffer: *mut c_void, text: *const c_char, len: c_int);
    pub fn gtk_text_buffer_get_start_iter(buffer: *mut c_void, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_end_iter(buffer: *mut c_void, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_line_count(buffer: *mut c_void) -> c_int;
    pub fn gtk_text_buffer_get_iter_at_line(
        buffer: *mut c_void,
        iter: *mut GtkTextIter,
        line_number: c_int,
    ) -> c_int;
    pub fn gtk_text_buffer_delete(
        buffer: *mut c_void,
        start: *mut GtkTextIter,
        end: *mut GtkTextIter,
    );
    pub fn gtk_text_buffer_get_insert(buffer: *mut c_void) -> *mut c_void;
    pub fn gtk_text_buffer_place_cursor(buffer: *mut c_void, where_iter: *const GtkTextIter);
    pub fn gtk_text_buffer_insert(
        buffer: *mut c_void,
        iter: *mut GtkTextIter,
        text: *const c_char,
        len: c_int,
    );
    pub fn gtk_text_buffer_get_text(
        buffer: *mut c_void,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
        include_hidden_chars: c_int,
    ) -> *mut c_char;

    pub fn gtk_widget_get_first_child(widget: Widget) -> Widget;
    pub fn gtk_widget_set_hexpand(widget: Widget, expand: c_int);
    pub fn gtk_widget_set_vexpand(widget: Widget, expand: c_int);
    pub fn gtk_widget_set_halign(widget: Widget, align: c_int);
    pub fn gtk_widget_set_valign(widget: Widget, align: c_int);
    pub fn gtk_widget_set_margin_top(widget: Widget, margin: c_int);
    pub fn gtk_widget_set_margin_bottom(widget: Widget, margin: c_int);
    pub fn gtk_widget_set_margin_start(widget: Widget, margin: c_int);
    pub fn gtk_widget_set_margin_end(widget: Widget, margin: c_int);
    pub fn gtk_widget_set_size_request(widget: Widget, width: c_int, height: c_int);
    pub fn gtk_widget_get_width(widget: Widget) -> c_int;
    pub fn gtk_widget_get_height(widget: Widget) -> c_int;
    pub fn gtk_widget_set_visible(widget: Widget, visible: c_int);
    pub fn gtk_widget_get_visible(widget: Widget) -> c_int;
    pub fn gtk_widget_set_sensitive(widget: Widget, sensitive: c_int);
    pub fn gtk_widget_set_tooltip_text(widget: Widget, text: *const c_char);
    pub fn gtk_widget_add_css_class(widget: Widget, css_class: *const c_char);
    pub fn gtk_widget_remove_css_class(widget: Widget, css_class: *const c_char);
    pub fn gtk_widget_grab_focus(widget: Widget) -> c_int;
    pub fn gtk_widget_add_controller(widget: Widget, controller: *mut c_void);
    pub fn gtk_event_controller_key_new() -> *mut c_void;

    pub fn gtk_css_provider_new() -> *mut c_void;
    pub fn gtk_css_provider_load_from_string(provider: *mut c_void, string: *const c_char);
    pub fn gtk_settings_get_default() -> *mut c_void;
    pub fn gdk_display_get_default() -> *mut c_void;
    pub fn gtk_style_context_add_provider_for_display(
        display: *mut c_void,
        provider: *mut c_void,
        priority: c_uint,
    );
    pub fn gtk_style_context_remove_provider_for_display(
        display: *mut c_void,
        provider: *mut c_void,
    );

    pub fn gtk_file_dialog_new() -> *mut c_void;
    pub fn gtk_file_dialog_set_title(dialog: *mut c_void, title: *const c_char);
    pub fn gtk_file_dialog_set_modal(dialog: *mut c_void, modal: c_int);
    pub fn gtk_file_dialog_set_initial_name(dialog: *mut c_void, name: *const c_char);
    pub fn gtk_file_dialog_open(
        dialog: *mut c_void,
        parent: Widget,
        cancellable: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
        user_data: *mut c_void,
    );
    pub fn gtk_file_dialog_open_finish(
        dialog: *mut c_void,
        result: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    pub fn gtk_file_dialog_save(
        dialog: *mut c_void,
        parent: Widget,
        cancellable: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
        user_data: *mut c_void,
    );
    pub fn gtk_file_dialog_save_finish(
        dialog: *mut c_void,
        result: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
}

#[link(name = "gio-2.0")]
extern "C" {
    pub fn g_application_run(
        application: *mut c_void,
        argc: c_int,
        argv: *mut *mut c_char,
    ) -> c_int;
    pub fn g_application_quit(application: *mut c_void);
    pub fn g_file_get_path(file: *mut c_void) -> *mut c_char;
}

#[link(name = "gobject-2.0")]
extern "C" {
    pub fn g_signal_connect_data(
        instance: *mut c_void,
        detailed_signal: *const c_char,
        c_handler: *const c_void,
        data: *mut c_void,
        destroy_data: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
        connect_flags: c_int,
    ) -> usize;
    pub fn g_object_set(object: *mut c_void, first_property_name: *const c_char, ...);
    pub fn g_object_unref(object: *mut c_void);
}

#[link(name = "glib-2.0")]
extern "C" {
    pub fn g_timeout_add_full(
        priority: c_int,
        interval: c_uint,
        function: unsafe extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
        notify: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_uint;
    pub fn g_source_remove(tag: c_uint) -> c_int;
    pub fn g_free(mem: *mut c_void);
}

pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap())
}

pub fn init_check() -> bool {
    unsafe { gtk_init_check() != 0 }
}

pub fn box_new(vertical: bool, spacing: i32) -> Widget {
    unsafe {
        gtk_box_new(
            if vertical {
                GTK_ORIENTATION_VERTICAL
            } else {
                GTK_ORIENTATION_HORIZONTAL
            },
            spacing,
        )
    }
}

pub fn box_append(container: Widget, child: Widget) {
    unsafe { gtk_box_append(container, child) }
}

pub fn clear_box(container: Widget) {
    unsafe {
        loop {
            let child = gtk_widget_get_first_child(container);
            if child.is_null() {
                break;
            }
            gtk_box_remove(container, child);
        }
    }
}

pub fn set_margins(w: Widget, top: i32, bottom: i32, start: i32, end: i32) {
    unsafe {
        gtk_widget_set_margin_top(w, top);
        gtk_widget_set_margin_bottom(w, bottom);
        gtk_widget_set_margin_start(w, start);
        gtk_widget_set_margin_end(w, end);
    }
}

pub fn set_all_margins(w: Widget, m: i32) {
    set_margins(w, m, m, m, m);
}

pub fn add_css(w: Widget, cls: &str) {
    let cs = cstr(cls);
    unsafe { gtk_widget_add_css_class(w, cs.as_ptr()) }
}

pub fn remove_css(w: Widget, cls: &str) {
    let cs = cstr(cls);
    unsafe { gtk_widget_remove_css_class(w, cs.as_ptr()) }
}

pub fn set_tooltip(w: Widget, tip: &str) {
    let cs = cstr(tip);
    unsafe { gtk_widget_set_tooltip_text(w, cs.as_ptr()) }
}

pub fn set_visible(w: Widget, vis: bool) {
    unsafe { gtk_widget_set_visible(w, if vis { 1 } else { 0 }) }
}

pub fn set_sensitive(w: Widget, sens: bool) {
    unsafe { gtk_widget_set_sensitive(w, if sens { 1 } else { 0 }) }
}

pub fn set_expand(w: Widget, hexpand: bool, vexpand: bool) {
    unsafe {
        gtk_widget_set_hexpand(w, if hexpand { 1 } else { 0 });
        gtk_widget_set_vexpand(w, if vexpand { 1 } else { 0 });
    }
}

pub fn label_new(text: &str) -> Widget {
    let cs = cstr(text);
    unsafe {
        let w = gtk_label_new(cs.as_ptr());
        gtk_label_set_xalign(w, 0.0);
        gtk_label_set_wrap(w, 1);
        gtk_label_set_wrap_mode(w, PANGO_WRAP_WORD_CHAR);
        w
    }
}

pub fn label_markup_wrap(markup: &str) -> Widget {
    let cs = cstr("");
    let ms = cstr(markup);
    unsafe {
        let w = gtk_label_new(cs.as_ptr());
        gtk_label_set_markup(w, ms.as_ptr());
        gtk_label_set_xalign(w, 0.0);
        gtk_label_set_wrap(w, 1);
        gtk_label_set_wrap_mode(w, PANGO_WRAP_WORD_CHAR);
        w
    }
}

pub fn label_single_line(text: &str) -> Widget {
    let cs = cstr(text);
    unsafe {
        let w = gtk_label_new(cs.as_ptr());
        gtk_label_set_xalign(w, 0.0);
        gtk_label_set_wrap(w, 0);
        gtk_label_set_single_line_mode(w, 1);
        gtk_widget_set_valign(w, GTK_ALIGN_CENTER);
        w
    }
}

pub fn muted_single_line(text: &str) -> Widget {
    let l = label_single_line(text);
    add_css(l, "strata-muted");
    l
}

pub fn label_markup_single_line(markup: &str) -> Widget {
    let cs = cstr("");
    let ms = cstr(markup);
    unsafe {
        let w = gtk_label_new(cs.as_ptr());
        gtk_label_set_markup(w, ms.as_ptr());
        gtk_label_set_xalign(w, 0.0);
        gtk_label_set_wrap(w, 0);
        gtk_label_set_single_line_mode(w, 1);
        gtk_widget_set_valign(w, GTK_ALIGN_CENTER);
        w
    }
}

pub fn label_set_text(w: Widget, text: &str) {
    let cs = cstr(text);
    unsafe { gtk_label_set_text(w, cs.as_ptr()) }
}

pub fn title_label(text: &str) -> Widget {
    let l = label_new(text);
    add_css(l, "strata-title");
    l
}

pub fn section_label(text: &str) -> Widget {
    let l = label_new(text);
    add_css(l, "strata-section");
    l
}

pub fn muted_label(text: &str) -> Widget {
    let l = label_new(text);
    add_css(l, "strata-muted");
    l
}

pub fn badge_label(text: &str, status: &str) -> Widget {
    let cs = cstr(text);
    unsafe {
        let w = gtk_label_new(cs.as_ptr());
        gtk_widget_set_valign(w, GTK_ALIGN_CENTER);
        gtk_widget_set_halign(w, GTK_ALIGN_START);
        add_css(w, "strata-badge");
        match status {
            "ok" => add_css(w, "strata-badge-ok"),
            "warn" => add_css(w, "strata-badge-warn"),
            "fail" => add_css(w, "strata-badge-fail"),
            "info" => add_css(w, "strata-badge-info"),
            _ => add_css(w, "strata-badge-ok"),
        }
        w
    }
}

pub fn panel_box(spacing: i32) -> Widget {
    let b = box_new(true, spacing);
    add_css(b, "strata-panel");
    b
}

pub fn inset_box(spacing: i32) -> Widget {
    let b = box_new(true, spacing);
    add_css(b, "strata-panel-inset");
    b
}

pub fn separator_h() -> Widget {
    unsafe { gtk_separator_new(GTK_ORIENTATION_HORIZONTAL) }
}

pub fn disclosure_box(title: &str, expanded: bool, child: Widget) -> Widget {
    let cs = cstr(title);
    unsafe {
        let exp = gtk_expander_new(cs.as_ptr());
        gtk_expander_set_child(exp, child);
        gtk_expander_set_expanded(exp, if expanded { 1 } else { 0 });
        exp
    }
}

pub fn list_row_box() -> Widget {
    let row = box_new(false, 12);
    add_css(row, "strata-list-row");
    row
}

pub fn code_pill_label(text: &str) -> Widget {
    let l = label_new(text);
    add_css(l, "strata-code-pill");
    unsafe {
        gtk_label_set_wrap(l, 0);
        gtk_widget_set_valign(l, GTK_ALIGN_CENTER);
    }
    l
}

pub fn eyebrow_label(text: &str) -> Widget {
    let l = label_new(text);
    add_css(l, "strata-eyebrow");
    unsafe {
        gtk_label_set_wrap(l, 0);
        gtk_label_set_ellipsize(l, PANGO_ELLIPSIZE_END);
    }
    l
}

pub fn stat_tile(eyebrow: &str, value: &str, subtitle: &str, tone: Option<&str>) -> Widget {
    let card = box_new(true, 4);
    add_css(card, "strata-stat-tile");
    set_expand(card, true, false);
    box_append(card, eyebrow_label(eyebrow));
    let val_lbl = label_new(value);
    add_css(val_lbl, "strata-stat-val");
    if let Some(t) = tone {
        match t {
            "ok" => add_css(val_lbl, "strata-stat-val-ok"),
            "warn" => add_css(val_lbl, "strata-stat-val-warn"),
            "fail" => add_css(val_lbl, "strata-stat-val-fail"),
            _ => {}
        }
    }
    unsafe {
        gtk_label_set_wrap(val_lbl, 0);
        gtk_label_set_ellipsize(val_lbl, PANGO_ELLIPSIZE_END);
    }
    box_append(card, val_lbl);
    if !subtitle.is_empty() {
        let sub = muted_label(subtitle);
        unsafe {
            gtk_label_set_wrap(sub, 0);
            gtk_label_set_ellipsize(sub, PANGO_ELLIPSIZE_END);
        }
        box_append(card, sub);
    }
    card
}

pub fn empty_state_box(icon_name: &str, title: &str, subtitle: &str) -> Widget {
    let wrap = box_new(true, 5);
    add_css(wrap, "strata-empty-state");
    unsafe {
        gtk_widget_set_halign(wrap, GTK_ALIGN_FILL);
    }
    let ico = icon_sized(icon_name, 24);
    add_css(ico, "strata-muted");
    unsafe { gtk_widget_set_halign(ico, GTK_ALIGN_CENTER) };
    let tl = label_new(title);
    add_css(tl, "strata-section");
    unsafe {
        gtk_widget_set_halign(tl, GTK_ALIGN_CENTER);
        gtk_label_set_xalign(tl, 0.5);
    }
    let sl = muted_label(subtitle);
    unsafe {
        gtk_widget_set_halign(sl, GTK_ALIGN_CENTER);
        gtk_label_set_xalign(sl, 0.5);
    }
    box_append(wrap, ico);
    box_append(wrap, tl);
    box_append(wrap, sl);
    wrap
}

pub fn swatch_chip(css_class: &str, tooltip: &str) -> Widget {
    let chip = box_new(false, 0);
    add_css(chip, "strata-swatch");
    add_css(chip, css_class);
    set_expand(chip, true, false);
    set_tooltip(chip, tooltip);
    chip
}

fn raw_button_new(label: &str) -> Widget {
    let cs = cstr(label);
    unsafe {
        let b = gtk_button_new_with_label(cs.as_ptr());
        gtk_widget_set_halign(b, GTK_ALIGN_START);
        gtk_widget_set_valign(b, GTK_ALIGN_CENTER);
        b
    }
}

pub fn button_new(label: &str) -> Widget {
    let b = raw_button_new(label);
    add_css(b, "strata-btn");
    b
}

pub fn primary_button_new(label: &str) -> Widget {
    let b = raw_button_new(label);
    add_css(b, "strata-primary-btn");
    b
}

pub fn tonal_button_new(label: &str) -> Widget {
    let b = raw_button_new(label);
    add_css(b, "strata-tonal-btn");
    b
}

pub fn chip_button_new(label: &str) -> Widget {
    let b = raw_button_new(label);
    add_css(b, "strata-chip-btn");
    b
}

pub fn danger_button_new(label: &str) -> Widget {
    let b = raw_button_new(label);
    add_css(b, "strata-danger-btn");
    b
}

pub fn icon_new(icon_name: &str) -> Widget {
    let cs = cstr(icon_name);
    unsafe { gtk_image_new_from_icon_name(cs.as_ptr()) }
}

pub fn icon_sized(icon_name: &str, px: i32) -> Widget {
    let ico = icon_new(icon_name);
    unsafe { gtk_image_set_pixel_size(ico, px) };
    ico
}

pub fn icon_button_new(icon_name: &str, tooltip: &str) -> Widget {
    let btn = unsafe { gtk_button_new() };
    let ico = icon_sized(icon_name, 16);
    unsafe {
        gtk_button_set_child(btn, ico);
        gtk_widget_set_valign(btn, GTK_ALIGN_CENTER);
    }
    let tip = cstr(tooltip);
    unsafe { gtk_widget_set_tooltip_text(btn, tip.as_ptr()) };
    add_css(btn, "strata-icon-btn");
    btn
}

pub fn nav_item_button(icon_name: &str, label: &str) -> (Widget, Widget) {
    let btn = unsafe { gtk_button_new() };
    let row = box_new(false, 9);
    let ico = icon_sized(icon_name, 15);
    let lbl = label_single_line(label);
    set_expand(lbl, true, false);
    let badge = label_single_line("");
    add_css(badge, "strata-nav-badge");
    set_visible(badge, false);
    unsafe {
        gtk_widget_set_valign(row, GTK_ALIGN_CENTER);
        gtk_widget_set_hexpand(row, 1);
    }
    box_append(row, ico);
    box_append(row, lbl);
    box_append(row, badge);
    unsafe { gtk_button_set_child(btn, row) };
    add_css(btn, "strata-nav-btn");
    (btn, badge)
}

pub fn entry_new(placeholder: &str, initial: &str) -> Widget {
    let ph = cstr(placeholder);
    let init = cstr(initial);
    unsafe {
        let e = gtk_entry_new();
        gtk_entry_set_placeholder_text(e, ph.as_ptr());
        gtk_editable_set_width_chars(e, 8);
        if !initial.is_empty() {
            gtk_editable_set_text(e, init.as_ptr());
        }
        e
    }
}

pub fn password_entry_new() -> Widget {
    unsafe {
        let e = gtk_password_entry_new();
        gtk_password_entry_set_show_peek_icon(e, 1);
        gtk_editable_set_width_chars(e, 8);
        e
    }
}

pub fn get_editable_text(w: Widget) -> String {
    unsafe {
        let ptr = gtk_editable_get_text(w);
        if ptr.is_null() {
            String::new()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

pub fn set_editable_text(w: Widget, text: &str) {
    let cs = cstr(text);
    unsafe { gtk_editable_set_text(w, cs.as_ptr()) }
}

pub fn dropdown_new(items: &[&str], selected: usize) -> Widget {
    let cstrings: Vec<CString> = items.iter().map(|s| cstr(s)).collect();
    let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(ptr::null());
    unsafe {
        let dd = gtk_drop_down_new_from_strings(ptrs.as_ptr());
        if selected < items.len() {
            gtk_drop_down_set_selected(dd, selected as c_uint);
        }
        dd
    }
}

pub fn dropdown_selected(dd: Widget) -> usize {
    unsafe { gtk_drop_down_get_selected(dd) as usize }
}

pub fn dropdown_set_selected(dd: Widget, idx: usize) {
    unsafe { gtk_drop_down_set_selected(dd, idx as c_uint) }
}

pub fn spin_new(min: f64, max: f64, step: f64, initial: f64) -> Widget {
    unsafe {
        let s = gtk_spin_button_new_with_range(min, max, step);
        gtk_spin_button_set_value(s, initial);
        s
    }
}

pub fn spin_get_int(spin: Widget) -> i32 {
    unsafe { gtk_spin_button_get_value_as_int(spin) }
}

pub fn spin_set_val(spin: Widget, val: f64) {
    unsafe { gtk_spin_button_set_value(spin, val) }
}

pub fn switch_new(active: bool) -> Widget {
    unsafe {
        let sw = gtk_switch_new();
        gtk_switch_set_active(sw, if active { 1 } else { 0 });
        gtk_widget_set_valign(sw, GTK_ALIGN_CENTER);
        gtk_widget_set_halign(sw, GTK_ALIGN_START);
        sw
    }
}

pub fn switch_get(sw: Widget) -> bool {
    unsafe { gtk_switch_get_active(sw) != 0 }
}

pub fn switch_set(sw: Widget, active: bool) {
    unsafe { gtk_switch_set_active(sw, if active { 1 } else { 0 }) }
}

pub fn check_new(label: &str, active: bool) -> Widget {
    unsafe {
        let cb = gtk_check_button_new();
        let lbl = label_new(label);
        gtk_widget_set_valign(lbl, GTK_ALIGN_CENTER);
        gtk_check_button_set_child(cb, lbl);
        gtk_check_button_set_active(cb, if active { 1 } else { 0 });
        cb
    }
}

pub fn check_get(cb: Widget) -> bool {
    unsafe { gtk_check_button_get_active(cb) != 0 }
}

pub fn check_set(cb: Widget, active: bool) {
    unsafe { gtk_check_button_set_active(cb, if active { 1 } else { 0 }) }
}

pub fn scrolled_new(child: Widget) -> Widget {
    unsafe {
        let sw = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_scrolled_window_set_child(sw, child);
        set_expand(sw, true, true);
        sw
    }
}

pub fn scrolled_page_new(child: Widget) -> Widget {
    unsafe {
        let sw = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(sw, GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
        gtk_scrolled_window_set_child(sw, child);
        set_expand(sw, true, true);
        sw
    }
}

pub fn flow_box_new(col_spacing: u32, row_spacing: u32) -> Widget {
    unsafe {
        let fb = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(fb, GTK_SELECTION_NONE);
        gtk_flow_box_set_homogeneous(fb, 0);
        gtk_flow_box_set_column_spacing(fb, col_spacing);
        gtk_flow_box_set_row_spacing(fb, row_spacing);
        fb
    }
}

pub fn flow_box_append(fb: Widget, child: Widget) {
    unsafe { gtk_flow_box_append(fb, child) }
}

pub fn text_view_new(editable: bool, monospace: bool) -> Widget {
    unsafe {
        let tv = gtk_text_view_new();
        gtk_text_view_set_editable(tv, if editable { 1 } else { 0 });
        gtk_text_view_set_cursor_visible(tv, if editable { 1 } else { 0 });
        gtk_text_view_set_monospace(tv, if monospace { 1 } else { 0 });
        gtk_text_view_set_wrap_mode(tv, GTK_WRAP_WORD_CHAR);
        gtk_text_view_set_left_margin(tv, 8);
        gtk_text_view_set_right_margin(tv, 8);
        gtk_text_view_set_top_margin(tv, 8);
        gtk_text_view_set_bottom_margin(tv, 8);
        tv
    }
}

pub fn text_view_set_text(tv: Widget, text: &str) {
    let cs = cstr(text);
    unsafe {
        let buf = gtk_text_view_get_buffer(tv);
        gtk_text_buffer_set_text(buf, cs.as_ptr(), -1);
    }
}

pub fn text_view_append_line(tv: Widget, line: &str) {
    let mut with_nl = line.to_string();
    if !with_nl.ends_with('\n') {
        with_nl.push('\n');
    }
    text_view_append_chunk_bounded(tv, &with_nl, 600);
}

/// Appends a pre-batched chunk of text to a `GtkTextView` while keeping the
/// in-memory `GtkTextBuffer` bounded to `max_lines` so long `nixos-install`
/// runs never bloat GTK memory or stall layout.
pub fn text_view_append_chunk_bounded(tv: Widget, chunk: &str, max_lines: i32) {
    if chunk.is_empty() {
        return;
    }
    let cs = cstr(chunk);
    unsafe {
        let buf = gtk_text_view_get_buffer(tv);
        let mut iter = GtkTextIter::default();
        gtk_text_buffer_get_end_iter(buf, &mut iter);
        gtk_text_buffer_insert(buf, &mut iter, cs.as_ptr(), -1);
        if max_lines > 0 {
            let total = gtk_text_buffer_get_line_count(buf);
            if total > max_lines {
                let trim_to = total - max_lines;
                let mut start = GtkTextIter::default();
                let mut cut = GtkTextIter::default();
                gtk_text_buffer_get_start_iter(buf, &mut start);
                gtk_text_buffer_get_iter_at_line(buf, &mut cut, trim_to);
                gtk_text_buffer_delete(buf, &mut start, &mut cut);
            }
        }
        let mut end_iter = GtkTextIter::default();
        gtk_text_buffer_get_end_iter(buf, &mut end_iter);
        gtk_text_buffer_place_cursor(buf, &end_iter);
        let mark = gtk_text_buffer_get_insert(buf);
        gtk_text_view_scroll_mark_onscreen(tv, mark);
    }
}

pub fn text_view_get_text(tv: Widget) -> String {
    unsafe {
        let buf = gtk_text_view_get_buffer(tv);
        let mut start = GtkTextIter::default();
        let mut end = GtkTextIter::default();
        gtk_text_buffer_get_start_iter(buf, &mut start);
        gtk_text_buffer_get_end_iter(buf, &mut end);
        let ptr = gtk_text_buffer_get_text(buf, &start, &end, 1);
        if ptr.is_null() {
            String::new()
        } else {
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            g_free(ptr as *mut c_void);
            s
        }
    }
}

pub fn set_prefer_dark_theme(prefer_dark: bool) {
    let prop = cstr("gtk-application-prefer-dark-theme");
    unsafe {
        let settings = gtk_settings_get_default();
        if !settings.is_null() {
            g_object_set(
                settings,
                prop.as_ptr(),
                if prefer_dark { 1 as c_int } else { 0 as c_int },
                ptr::null::<c_void>(),
            );
        }
    }
}

pub fn apply_global_css(provider: *mut c_void, css: &str) {
    let cs = cstr(css);
    unsafe {
        gtk_css_provider_load_from_string(provider, cs.as_ptr());
        let display = gdk_display_get_default();
        if !display.is_null() {
            gtk_style_context_remove_provider_for_display(display, provider);
            gtk_style_context_add_provider_for_display(
                display,
                provider,
                GTK_STYLE_PROVIDER_PRIORITY_USER,
            );
        }
    }
}

pub fn escape_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

unsafe extern "C" fn drop_closure<F>(data: *mut c_void, _closure: *mut c_void) {
    if !data.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            drop(Box::from_raw(data as *mut F));
        }));
    }
}

unsafe extern "C" fn drop_boxed<F>(data: *mut c_void) {
    if !data.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            drop(Box::from_raw(data as *mut F));
        }));
    }
}

fn connect_void_signal<F: Fn() + 'static>(widget: Widget, signal: &str, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn() + 'static>(_w: *mut c_void, data: *mut c_void) {
        if let Err(_) = catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            f();
        })) {
            eprintln!("strata-desktop: panic caught inside GTK callback");
        }
    }
    let sig = cstr(signal);
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            widget.as_ptr(),
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_clicked<F: Fn() + 'static>(button: Widget, cb: F) {
    connect_void_signal(button, "clicked", cb);
}

pub fn connect_destroy<F: Fn() + 'static>(widget: Widget, cb: F) {
    connect_void_signal(widget, "destroy", cb);
}

pub fn connect_close_request<F: Fn() -> bool + 'static>(window: Widget, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn() -> bool + 'static>(
        _w: *mut c_void,
        data: *mut c_void,
    ) -> c_int {
        match catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            if f() { 1 } else { 0 }
        })) {
            Ok(v) => v,
            Err(_) => {
                eprintln!("strata-desktop: panic caught inside GTK close-request callback");
                0
            }
        }
    }
    let sig = cstr("close-request");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            window.as_ptr(),
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_changed<F: Fn() + 'static>(editable: Widget, cb: F) {
    connect_void_signal(editable, "changed", cb);
}

pub fn connect_activate<F: Fn(*mut c_void) + 'static>(app: *mut c_void, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn(*mut c_void) + 'static>(
        obj: *mut c_void,
        data: *mut c_void,
    ) {
        if let Err(_) = catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            f(obj);
        })) {
            eprintln!("strata-desktop: panic caught inside GTK activate callback");
        }
    }
    let sig = cstr("activate");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            app,
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_entry_activate<F: Fn() + 'static>(entry: Widget, cb: F) {
    connect_activate(entry.as_ptr(), move |_| cb());
}

pub fn connect_switch_active<F: Fn(bool) + 'static>(sw: Widget, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn(bool) + 'static>(
        obj: Widget,
        _pspec: *mut c_void,
        data: *mut c_void,
    ) {
        if let Err(_) = catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            f(gtk_switch_get_active(obj) != 0);
        })) {
            eprintln!("strata-desktop: panic caught inside GTK switch callback");
        }
    }
    let sig = cstr("notify::active");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            sw.as_ptr(),
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_dropdown_selected<F: Fn(usize) + 'static>(dd: Widget, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn(usize) + 'static>(
        obj: Widget,
        _pspec: *mut c_void,
        data: *mut c_void,
    ) {
        if let Err(_) = catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            f(gtk_drop_down_get_selected(obj) as usize);
        })) {
            eprintln!("strata-desktop: panic caught inside GTK dropdown callback");
        }
    }
    let sig = cstr("notify::selected");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            dd.as_ptr(),
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_check_toggled<F: Fn(bool) + 'static>(cb_widget: Widget, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn(bool) + 'static>(
        obj: Widget,
        data: *mut c_void,
    ) {
        if let Err(_) = catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            f(gtk_check_button_get_active(obj) != 0);
        })) {
            eprintln!("strata-desktop: panic caught inside GTK check-button callback");
        }
    }
    let sig = cstr("toggled");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            cb_widget.as_ptr(),
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
    }
}

pub fn connect_key_pressed<F: Fn(u32, u32) -> bool + 'static>(widget: Widget, cb: F) {
    unsafe extern "C" fn trampoline<F: Fn(u32, u32) -> bool + 'static>(
        _ctrl: *mut c_void,
        keyval: c_uint,
        _keycode: c_uint,
        state: c_uint,
        data: *mut c_void,
    ) -> c_int {
        match catch_unwind(AssertUnwindSafe(|| {
            let f = &*(data as *const F);
            if f(keyval, state) { 1 } else { 0 }
        })) {
            Ok(v) => v,
            Err(_) => {
                eprintln!("strata-desktop: panic caught inside GTK key-pressed callback");
                0
            }
        }
    }
    let ctrl = unsafe { gtk_event_controller_key_new() };
    let sig = cstr("key-pressed");
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_signal_connect_data(
            ctrl,
            sig.as_ptr(),
            trampoline::<F> as *const c_void,
            raw as *mut c_void,
            Some(drop_closure::<F>),
            0,
        );
        gtk_widget_add_controller(widget, ctrl);
    }
}

pub fn add_timeout<F: FnMut() -> bool + 'static>(interval_ms: u32, cb: F) -> u32 {
    unsafe extern "C" fn trampoline<F: FnMut() -> bool + 'static>(data: *mut c_void) -> c_int {
        match catch_unwind(AssertUnwindSafe(|| {
            let f = &mut *(data as *mut F);
            if f() { 1 } else { 0 }
        })) {
            Ok(v) => v,
            Err(_) => {
                eprintln!("strata-desktop: panic caught inside GLib timeout callback");
                0
            }
        }
    }
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        g_timeout_add_full(
            0,
            interval_ms,
            trampoline::<F>,
            raw as *mut c_void,
            Some(drop_boxed::<F>),
        )
    }
}

pub fn open_file_dialog<F: FnOnce(String) + 'static>(parent: Widget, title: &str, cb: F) {
    unsafe extern "C" fn on_open<F: FnOnce(String) + 'static>(
        source: *mut c_void,
        res: *mut c_void,
        data: *mut c_void,
    ) {
        let gfile = gtk_file_dialog_open_finish(source, res, ptr::null_mut());
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let cb_box = *Box::from_raw(data as *mut F);
            if !gfile.is_null() {
                let path_ptr = g_file_get_path(gfile);
                if !path_ptr.is_null() {
                    let s = CStr::from_ptr(path_ptr).to_string_lossy().into_owned();
                    g_free(path_ptr as *mut c_void);
                    cb_box(s);
                }
            }
        }));
        if !gfile.is_null() {
            g_object_unref(gfile);
        }
        g_object_unref(source);
    }

    let c_title = cstr(title);
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        let dlg = gtk_file_dialog_new();
        gtk_file_dialog_set_title(dlg, c_title.as_ptr());
        gtk_file_dialog_set_modal(dlg, 1);
        gtk_file_dialog_open(dlg, parent, ptr::null_mut(), on_open::<F>, raw as *mut c_void);
    }
}

pub fn save_file_dialog<F: FnOnce(String) + 'static>(
    parent: Widget,
    title: &str,
    default_name: &str,
    cb: F,
) {
    unsafe extern "C" fn on_save<F: FnOnce(String) + 'static>(
        source: *mut c_void,
        res: *mut c_void,
        data: *mut c_void,
    ) {
        let gfile = gtk_file_dialog_save_finish(source, res, ptr::null_mut());
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let cb_box = *Box::from_raw(data as *mut F);
            if !gfile.is_null() {
                let path_ptr = g_file_get_path(gfile);
                if !path_ptr.is_null() {
                    let s = CStr::from_ptr(path_ptr).to_string_lossy().into_owned();
                    g_free(path_ptr as *mut c_void);
                    cb_box(s);
                }
            }
        }));
        if !gfile.is_null() {
            g_object_unref(gfile);
        }
        g_object_unref(source);
    }

    let c_title = cstr(title);
    let c_name = cstr(default_name);
    let raw = Box::into_raw(Box::new(cb));
    unsafe {
        let dlg = gtk_file_dialog_new();
        gtk_file_dialog_set_title(dlg, c_title.as_ptr());
        gtk_file_dialog_set_initial_name(dlg, c_name.as_ptr());
        gtk_file_dialog_set_modal(dlg, 1);
        gtk_file_dialog_save(dlg, parent, ptr::null_mut(), on_save::<F>, raw as *mut c_void);
    }
}

pub fn show_confirm_modal<FY, FN>(
    parent: Widget,
    title: &str,
    summary: &str,
    detail_monospace: Option<&str>,
    confirm_label: &str,
    destructive: bool,
    on_confirm: FY,
    on_cancel: FN,
) where
    FY: Fn() + 'static,
    FN: Fn() + 'static,
{
    unsafe {
        let dlg = gtk_window_new();
        let c_title = cstr(title);
        gtk_window_set_title(dlg, c_title.as_ptr());
        gtk_window_set_default_size(
            dlg,
            if detail_monospace.is_some() { 680 } else { 480 },
            if detail_monospace.is_some() { 420 } else { 200 },
        );
        gtk_window_set_modal(dlg, 1);
        if !parent.is_null() {
            gtk_window_set_transient_for(dlg, parent);
        }
        add_css(dlg, "strata-window");

        let root = box_new(true, 12);
        set_all_margins(root, 18);

        let sum_lbl = label_new(summary);
        add_css(sum_lbl, "strata-section");
        box_append(root, sum_lbl);

        if let Some(detail) = detail_monospace {
            let tv = text_view_new(false, true);
            add_css(tv, "strata-log-view");
            text_view_set_text(tv, detail);
            let sw = scrolled_new(tv);
            set_expand(sw, true, true);
            box_append(root, sw);
        }

        let btn_row = box_new(false, 10);
        gtk_widget_set_halign(btn_row, GTK_ALIGN_END);

        let cancel_btn = button_new("Cancel");
        let ok_btn = if destructive {
            danger_button_new(confirm_label)
        } else {
            primary_button_new(confirm_label)
        };

        let cancel_slot: Rc<RefCell<Option<Box<dyn Fn()>>>> =
            Rc::new(RefCell::new(Some(Box::new(on_cancel))));

        let cancel_for_btn = cancel_slot.clone();
        connect_clicked(cancel_btn, move || {
            if let Some(cb) = cancel_for_btn.borrow_mut().take() {
                cb();
            }
            gtk_window_destroy(dlg);
        });

        let cancel_for_close = cancel_slot.clone();
        connect_close_request(dlg, move || {
            if let Some(cb) = cancel_for_close.borrow_mut().take() {
                cb();
            }
            false
        });

        let cancel_for_esc = cancel_slot.clone();
        connect_key_pressed(dlg, move |keyval, _| {
            if keyval == GDK_KEY_ESCAPE {
                if let Some(cb) = cancel_for_esc.borrow_mut().take() {
                    cb();
                }
                gtk_window_destroy(dlg);
                return true;
            }
            false
        });

        connect_clicked(ok_btn, move || {
            // Confirming suppresses the cancel callback on teardown.
            let _ = cancel_slot.borrow_mut().take();
            on_confirm();
            gtk_window_destroy(dlg);
        });

        box_append(btn_row, cancel_btn);
        box_append(btn_row, ok_btn);
        box_append(root, btn_row);

        gtk_window_set_child(dlg, root);
        gtk_window_present(dlg);
    }
}
