//! Reusable GPUI TextInput component supporting single-line, masked password,
//! and multiline editing, mouse selection, clipboard copy/cut/paste, and IME input.

use crate::theme::DesignTokens;
use gpui::{
    actions, div, fill, point, prelude::*, px, relative, size, App, Bounds, ClipboardItem,
    Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
};
use std::ops::Range;

actions!(
    strata_text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        EnterKey,
        Paste,
        Cut,
        Copy,
    ]
);

pub fn bind_text_input_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("enter", EnterKey, Some("TextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
    ]);
}

#[derive(Clone, Debug)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
}

impl EventEmitter<TextInputEvent> for TextInput {}

pub struct TextInput {
    pub focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    masked: bool,
    multiline: bool,
    mono: bool,
    height_px: f32,
    tokens: DesignTokens,
}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>, placeholder: impl Into<SharedString>, tokens: DesignTokens) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            masked: false,
            multiline: false,
            mono: false,
            height_px: 32.0,
            tokens,
        }
    }

    pub fn new_with_value(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        initial: impl Into<String>,
        tokens: DesignTokens,
    ) -> Self {
        let val = initial.into();
        let len = val.len();
        Self {
            focus_handle: cx.focus_handle(),
            content: val,
            placeholder: placeholder.into(),
            selected_range: len..len,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            masked: false,
            multiline: false,
            mono: false,
            height_px: 32.0,
            tokens,
        }
    }

    pub fn new_password(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        tokens: DesignTokens,
    ) -> Self {
        let mut s = Self::new(cx, placeholder, tokens);
        s.masked = true;
        s
    }

    pub fn new_multiline(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        height_px: f32,
        tokens: DesignTokens,
    ) -> Self {
        let mut s = Self::new(cx, placeholder, tokens);
        s.multiline = true;
        s.mono = true;
        s.height_px = height_px.max(120.0);
        s
    }

    pub fn set_mono(&mut self, mono: bool) {
        self.mono = mono;
    }

    pub fn set_tokens(&mut self, tokens: DesignTokens, cx: &mut Context<Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, s: impl Into<String>, cx: &mut Context<Self>) {
        self.content = s.into();
        let len = self.content.len();
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.emit(TextInputEvent::Changed(String::new()));
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn clamp_boundary(&self, idx: usize) -> usize {
        let mut i = idx.min(self.content.len());
        while i > 0 && !self.content.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        let clamped = self.clamp_boundary(offset);
        self.content[..clamped]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let clamped = self.clamp_boundary(offset);
        self.content[clamped..]
            .chars()
            .next()
            .map(|ch| clamped + ch.len_utf8())
            .unwrap_or(self.content.len())
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let c = self.clamp_boundary(offset);
        self.selected_range = c..c;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let c = self.clamp_boundary(offset);
        if self.selection_reversed {
            self.selected_range.start = c;
        } else {
            self.selected_range.end = c;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn content_byte_to_display_byte(&self, byte_idx: usize) -> usize {
        let c = self.clamp_boundary(byte_idx);
        if self.masked {
            self.content[..c].chars().count() * '•'.len_utf8()
        } else {
            c
        }
    }

    fn display_byte_to_content_byte(&self, disp_idx: usize) -> usize {
        if !self.masked {
            return self.clamp_boundary(disp_idx);
        }
        let bullet_len = '•'.len_utf8();
        let char_idx = disp_idx / bullet_len;
        self.content
            .char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(self.content.len())
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return self.content.len();
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let disp_idx = line.closest_index_for_x(position.x - bounds.left());
        self.display_byte_to_content_byte(disp_idx)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let c = self.clamp_boundary(offset);
        self.content[..c].chars().map(|ch| ch.len_utf16()).sum()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn enter_key(&mut self, _: &EnterKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.emit(TextInputEvent::Submit(self.content.clone()));
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        let s = self.selected_range.start;
        let e = self.selected_range.end;
        if let Some(sub) = self.content.get(s..e) {
            cx.write_to_clipboard(ClipboardItem::new_string(sub.to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        self.copy(&Copy, window, cx);
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let clean = if self.multiline {
                text
            } else {
                text.replace('\r', "").replace('\n', " ")
            };
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;
        let idx = self.index_for_mouse_position(ev.position);
        if ev.modifiers.shift {
            self.select_to(idx, cx);
        } else {
            self.move_to(idx, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let idx = self.index_for_mouse_position(ev.position);
            self.select_to(idx, cx);
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let s = self.clamp_boundary(range.start);
        let e = self.clamp_boundary(range.end);

        let inserted = if self.multiline {
            new_text.replace('\r', "")
        } else {
            new_text.replace('\r', "").replace('\n', "")
        };

        let mut next = String::with_capacity(self.content.len() - (e - s) + inserted.len());
        next.push_str(&self.content[..s]);
        next.push_str(&inserted);
        next.push_str(&self.content[e..]);
        self.content = next;

        let new_cursor = s + inserted.len();
        self.selected_range = new_cursor..new_cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.emit(TextInputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let s = self.clamp_boundary(range.start);
        let e = self.clamp_boundary(range.end);

        let mut next = String::with_capacity(self.content.len() - (e - s) + new_text.len());
        next.push_str(&self.content[..s]);
        next.push_str(new_text);
        next.push_str(&self.content[e..]);
        self.content = next;

        if !new_text.is_empty() {
            self.marked_range = Some(s..s + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .map(|nr| self.clamp_boundary(s + nr.start)..self.clamp_boundary(s + nr.end))
            .unwrap_or_else(|| (s + new_text.len())..(s + new_text.len()));
        cx.emit(TextInputEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let last_layout = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let d_start = self.content_byte_to_display_byte(range.start);
        let d_end = self.content_byte_to_display_byte(range.end);
        Some(Bounds::from_corners(
            point(bounds.left() + last_layout.x_for_index(d_start), bounds.top()),
            point(bounds.left() + last_layout.x_for_index(d_end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point_px: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point_px)?;
        let last_layout = self.last_layout.as_ref()?;
        let disp_idx = last_layout.index_for_x(point_px.x - line_point.x)?;
        let content_byte = self.display_byte_to_content_byte(disp_idx);
        Some(self.offset_to_utf16(content_byte))
    }
}

struct SingleLineTextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl IntoElement for SingleLineTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for SingleLineTextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let style = window.text_style();
        let tokens = input.tokens;
        let is_empty = input.content.is_empty();

        let (display_text, text_color): (SharedString, _) = if is_empty {
            (input.placeholder.clone(), tokens.fg_muted)
        } else if input.masked {
            let bullets: String = input.content.chars().map(|_| '•').collect();
            (bullets.into(), tokens.fg)
        } else {
            (input.content.clone().into(), tokens.fg)
        };

        let base_run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };

        let runs = if !is_empty && !input.masked {
            if let Some(marked) = input.marked_range.as_ref() {
                let s = marked.start.min(display_text.len());
                let e = marked.end.min(display_text.len());
                vec![
                    TextRun { len: s, ..base_run.clone() },
                    TextRun {
                        len: e.saturating_sub(s),
                        underline: Some(UnderlineStyle {
                            color: Some(base_run.color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..base_run.clone()
                    },
                    TextRun {
                        len: display_text.len().saturating_sub(e),
                        ..base_run
                    },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            } else {
                vec![base_run]
            }
        } else {
            vec![base_run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_disp = if is_empty {
            0
        } else {
            input.content_byte_to_display_byte(input.cursor_offset())
        };
        let (selection, cursor) = if input.selected_range.is_empty() || is_empty {
            let cx_pos = line.x_for_index(cursor_disp);
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cx_pos, bounds.top() + px(1.0)),
                        size(px(1.5), (bounds.bottom() - bounds.top() - px(2.0)).max(px(12.0))),
                    ),
                    tokens.primary,
                )),
            )
        } else {
            let s_disp = input.content_byte_to_display_byte(input.selected_range.start);
            let e_disp = input.content_byte_to_display_byte(input.selected_range.end);
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + line.x_for_index(s_disp), bounds.top()),
                        point(bounds.left() + line.x_for_index(e_disp), bounds.bottom()),
                    ),
                    tokens.primary_soft,
                )),
                None,
            )
        };

        PrepaintState {
            line: Some(line),
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(sel) = prepaint.selection.take() {
            window.paint_quad(sel);
        }
        if let Some(line) = prepaint.line.take() {
            let _ = line.paint(bounds.origin, window.line_height(), window, cx);
            if focus_handle.is_focused(window) {
                if let Some(cursor) = prepaint.cursor.take() {
                    window.paint_quad(cursor);
                }
            }
            self.input.update(cx, |inp, _| {
                inp.last_layout = Some(line);
                inp.last_bounds = Some(bounds);
            });
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let t = self.tokens;
        let border = if focused { t.primary } else { t.hairline_strong };

        let mut outer = div()
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::enter_key))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .bg(t.inset_bg)
            .border_1()
            .border_color(border)
            .rounded(px(6.0))
            .text_color(t.fg)
            .text_size(px(12.5))
            .line_height(px(20.0));

        if self.mono {
            outer = outer.font_family("JetBrains Mono");
        }

        if self.multiline {
            let preview_lines: Vec<String> = if self.content.is_empty() {
                vec![self.placeholder.to_string()]
            } else {
                self.content.lines().map(|l| l.to_string()).collect()
            };
            let is_empty = self.content.is_empty();
            return outer
                .id("multiline-input")
                .h(px(self.height_px))
                .p(px(10.0))
                .overflow_scroll()
                .text_size(px(11.5))
                .line_height(px(17.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(preview_lines.into_iter().map(move |ln| {
                    div()
                        .text_color(if is_empty { t.fg_muted } else { t.fg })
                        .child(if ln.is_empty() { " ".to_string() } else { ln })
                }))
                .into_any_element();
        }

        outer
            .min_h(px(self.height_px))
            .px(px(10.0))
            .py(px(5.0))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(SingleLineTextElement { input: cx.entity() })
            .into_any_element()
    }
}
