//! Reusable GPUI TextInput component supporting single-line, masked password,
//! and multiline editing, horizontal auto-scroll, mouse & multi-click selection,
//! word navigation, clipboard copy/cut/paste, and IME input.

use crate::theme::DesignTokens;
use gpui::{
    actions, div, fill, point, prelude::*, px, relative, size, App, Bounds, ClipboardItem, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style,
    TextRun, UTF16Selection, UnderlineStyle, Window,
};
use std::ops::Range;

actions!(
    strata_text_input,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectHome,
        SelectEnd,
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
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("up", Up, Some("TextInput")),
        KeyBinding::new("down", Down, Some("TextInput")),
        KeyBinding::new("ctrl-left", WordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-right", WordRight, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("shift-home", SelectHome, Some("TextInput")),
        KeyBinding::new("shift-end", SelectEnd, Some("TextInput")),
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

struct MultiLineLayoutRow {
    byte_start: usize,
    byte_end: usize,
    shaped: ShapedLine,
}

pub struct TextInput {
    pub focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    multi_rows: Vec<MultiLineLayoutRow>,
    multi_line_height: Pixels,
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

fn normalize_range(a: usize, b: usize) -> (usize, usize) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn prev_word_boundary(s: &str, offset: usize) -> usize {
    let mut idx = offset.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    let mut it = s[..idx].char_indices().rev().peekable();
    while let Some(&(_, c)) = it.peek() {
        if !c.is_whitespace() {
            break;
        }
        it.next();
    }
    let Some(&(_, first)) = it.peek() else {
        return 0;
    };
    let word = is_word_char(first);
    let mut res = 0;
    for (i, c) in it {
        if is_word_char(c) != word || c.is_whitespace() {
            return res;
        }
        res = i;
    }
    res
}

fn next_word_boundary(s: &str, offset: usize) -> usize {
    let mut idx = offset.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    let mut it = s[idx..].char_indices().peekable();
    let Some(&(_, first)) = it.peek() else {
        return s.len();
    };
    if first.is_whitespace() {
        for (rel, c) in it {
            if !c.is_whitespace() {
                return idx + rel;
            }
        }
        return s.len();
    }
    let word = is_word_char(first);
    for (rel, c) in it {
        if is_word_char(c) != word || c.is_whitespace() {
            return idx + rel;
        }
    }
    s.len()
}

fn word_range_at(s: &str, offset: usize) -> Range<usize> {
    if s.is_empty() {
        return 0..0;
    }
    let mut idx = offset.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    if idx == s.len() {
        idx = s.char_indices().next_back().map(|(i, _)| i).unwrap_or(0);
    }
    let target_ch = s[idx..].chars().next().unwrap_or(' ');
    let target_is_word = is_word_char(target_ch);
    let mut start = idx;
    for (i, c) in s[..idx].char_indices().rev() {
        if is_word_char(c) != target_is_word || c.is_whitespace() != target_ch.is_whitespace() {
            break;
        }
        start = i;
    }
    let mut end = idx;
    for (rel, c) in s[idx..].char_indices() {
        if is_word_char(c) != target_is_word || c.is_whitespace() != target_ch.is_whitespace() {
            break;
        }
        end = idx + rel + c.len_utf8();
    }
    start..end
}

fn line_byte_ranges(s: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if ch == '\n' {
            out.push(start..i);
            start = i + 1;
        }
    }
    out.push(start..s.len());
    out
}

fn move_cursor_vertical(s: &str, cursor: usize, delta: isize) -> usize {
    let lines = line_byte_ranges(s);
    if lines.is_empty() {
        return 0;
    }
    let mut cur_row = lines.len() - 1;
    for (ix, r) in lines.iter().enumerate() {
        if cursor >= r.start && cursor <= r.end {
            cur_row = ix;
            break;
        }
    }
    let target_row = (cur_row as isize + delta).clamp(0, (lines.len() - 1) as isize) as usize;
    if target_row == cur_row {
        return if delta < 0 { 0 } else { s.len() };
    }
    let col_chars = s[lines[cur_row].start..cursor].chars().count();
    let target = &lines[target_row];
    s[target.start..target.end]
        .char_indices()
        .nth(col_chars)
        .map(|(rel, _)| target.start + rel)
        .unwrap_or(target.end)
}

impl TextInput {
    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        tokens: DesignTokens,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.0),
            multi_rows: Vec::new(),
            multi_line_height: px(17.0),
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
            scroll_x: px(0.0),
            multi_rows: Vec::new(),
            multi_line_height: px(17.0),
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

    #[allow(dead_code)]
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
        self.scroll_x = px(0.0);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_x = px(0.0);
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

    fn line_start_for(&self, offset: usize) -> usize {
        let c = self.clamp_boundary(offset);
        if !self.multiline {
            return 0;
        }
        self.content[..c].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    fn line_end_for(&self, offset: usize) -> usize {
        let c = self.clamp_boundary(offset);
        if !self.multiline {
            return self.content.len();
        }
        self.content[c..]
            .find('\n')
            .map(|rel| c + rel)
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
        if self.multiline {
            let Some(bounds) = self.last_bounds.as_ref() else {
                return self.content.len();
            };
            if self.multi_rows.is_empty() {
                return self.content.len();
            }
            if position.y < bounds.top() {
                return 0;
            }
            let lh = self.multi_line_height.max(px(1.0));
            let row_ix = ((position.y - bounds.top()) / lh).floor().max(0.0) as usize;
            let row = self
                .multi_rows
                .get(row_ix)
                .unwrap_or_else(|| self.multi_rows.last().unwrap());
            let rel_byte = row
                .shaped
                .closest_index_for_x((position.x - bounds.left()).max(px(0.0)));
            let clamped_rel = rel_byte.min(row.byte_end.saturating_sub(row.byte_start));
            return self.clamp_boundary(row.byte_start + clamped_rel);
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
        let x = position.x - bounds.left() + self.scroll_x;
        let disp_idx = line.closest_index_for_x(x);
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

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            let next = move_cursor_vertical(&self.content, self.cursor_offset(), -1);
            self.move_to(next, cx);
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            let next = move_cursor_vertical(&self.content, self.cursor_offset(), 1);
            self.move_to(next, cx);
        }
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = prev_word_boundary(&self.content, self.cursor_offset());
        self.move_to(target, cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = next_word_boundary(&self.content, self.cursor_offset());
        self.move_to(target, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        let start = self.line_start_for(self.cursor_offset());
        self.select_to(start, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.line_end_for(self.cursor_offset());
        self.select_to(end, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let start = self.line_start_for(self.cursor_offset());
        self.move_to(start, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.line_end_for(self.cursor_offset());
        self.move_to(end, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let target = prev_word_boundary(&self.content, self.cursor_offset());
            self.select_to(target, cx);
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
        let (s, e) = normalize_range(
            self.clamp_boundary(self.selected_range.start),
            self.clamp_boundary(self.selected_range.end),
        );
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
        if ev.click_count >= 3 {
            self.selected_range = 0..self.content.len();
            self.selection_reversed = false;
            cx.notify();
        } else if ev.click_count == 2 && !self.masked {
            self.selected_range = word_range_at(&self.content, idx);
            self.selection_reversed = false;
            cx.notify();
        } else if ev.modifiers.shift {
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
        let (s, e) = normalize_range(
            self.clamp_boundary(range.start),
            self.clamp_boundary(range.end),
        );
        actual_range.replace(self.range_to_utf16(&(s..e)));
        Some(self.content[s..e].to_string())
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
        let (s, e) = normalize_range(
            self.clamp_boundary(range.start),
            self.clamp_boundary(range.end),
        );

        let inserted = if self.multiline {
            new_text.replace('\r', "")
        } else {
            new_text.replace(['\r', '\n'], "")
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
        let (s, e) = normalize_range(
            self.clamp_boundary(range.start),
            self.clamp_boundary(range.end),
        );

        let inserted = if self.multiline {
            new_text.replace('\r', "")
        } else {
            new_text.replace(['\r', '\n'], "")
        };

        let mut next = String::with_capacity(self.content.len() - (e - s) + inserted.len());
        next.push_str(&self.content[..s]);
        next.push_str(&inserted);
        next.push_str(&self.content[e..]);
        self.content = next;

        if !inserted.is_empty() {
            self.marked_range = Some(s..s + inserted.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .map(|nr| {
                let (ns, ne) = normalize_range(
                    self.clamp_boundary(s + nr.start),
                    self.clamp_boundary(s + nr.end),
                );
                ns..ne
            })
            .unwrap_or_else(|| (s + inserted.len())..(s + inserted.len()));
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
        let range = self.range_from_utf16(&range_utf16);
        if self.multiline {
            let lh = self.multi_line_height.max(px(1.0));
            for (ix, row) in self.multi_rows.iter().enumerate() {
                if range.start >= row.byte_start && range.start <= row.byte_end {
                    let s_x = row.shaped.x_for_index(range.start - row.byte_start);
                    let e_rel = range.end.min(row.byte_end).saturating_sub(row.byte_start);
                    let e_x = row.shaped.x_for_index(e_rel);
                    let top = bounds.top() + lh * (ix as f32);
                    return Some(Bounds::from_corners(
                        point(bounds.left() + s_x, top),
                        point(bounds.left() + e_x, top + lh),
                    ));
                }
            }
            return None;
        }
        let last_layout = self.last_layout.as_ref()?;
        let d_start = self.content_byte_to_display_byte(range.start);
        let d_end = self.content_byte_to_display_byte(range.end);
        Some(Bounds::from_corners(
            point(
                bounds.left() + last_layout.x_for_index(d_start) - self.scroll_x,
                bounds.top(),
            ),
            point(
                bounds.left() + last_layout.x_for_index(d_end) - self.scroll_x,
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point_px: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.multiline {
            let idx = self.index_for_mouse_position(point_px);
            return Some(self.offset_to_utf16(idx));
        }
        let line_point = self.last_bounds?.localize(&point_px)?;
        let last_layout = self.last_layout.as_ref()?;
        let disp_idx = last_layout.index_for_x(line_point.x + self.scroll_x)?;
        let content_byte = self.display_byte_to_content_byte(disp_idx);
        Some(self.offset_to_utf16(content_byte))
    }
}

struct SingleLineTextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    scroll_x: Pixels,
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
                    TextRun {
                        len: s,
                        ..base_run.clone()
                    },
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
        let cx_pos = line.x_for_index(cursor_disp);

        // Keep the cursor horizontally visible inside `bounds` when text exceeds width.
        let avail_w = (bounds.size.width - px(4.0)).max(px(1.0));
        let mut scroll_x = if is_empty { px(0.0) } else { input.scroll_x };
        if cx_pos < scroll_x {
            scroll_x = cx_pos;
        } else if cx_pos > scroll_x + avail_w {
            scroll_x = cx_pos - avail_w;
        }
        let max_scroll = (line.width - avail_w).max(px(0.0));
        scroll_x = scroll_x.clamp(px(0.0), max_scroll);

        let (selection, cursor) = if input.selected_range.is_empty() || is_empty {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cx_pos - scroll_x, bounds.top() + px(1.0)),
                        size(
                            px(1.5),
                            (bounds.bottom() - bounds.top() - px(2.0)).max(px(12.0)),
                        ),
                    ),
                    tokens.primary,
                )),
            )
        } else {
            let s_disp = input.content_byte_to_display_byte(input.selected_range.start);
            let e_disp = input.content_byte_to_display_byte(input.selected_range.end);
            let sel_left = (bounds.left() + line.x_for_index(s_disp) - scroll_x).max(bounds.left());
            let sel_right =
                (bounds.left() + line.x_for_index(e_disp) - scroll_x).min(bounds.right());
            (
                (sel_right > sel_left).then(|| {
                    fill(
                        Bounds::from_corners(
                            point(sel_left, bounds.top()),
                            point(sel_right, bounds.bottom()),
                        ),
                        tokens.primary_soft,
                    )
                }),
                None,
            )
        };

        PrepaintState {
            line: Some(line),
            scroll_x,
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
            let paint_origin = point(bounds.origin.x - prepaint.scroll_x, bounds.origin.y);
            let _ = line.paint(paint_origin, window.line_height(), window, cx);
            if focus_handle.is_focused(window) {
                if let Some(cursor) = prepaint.cursor.take() {
                    window.paint_quad(cursor);
                }
            }
            let scroll_x = prepaint.scroll_x;
            self.input.update(cx, |inp, _| {
                inp.last_layout = Some(line);
                inp.last_bounds = Some(bounds);
                inp.scroll_x = scroll_x;
            });
        }
    }
}

struct MultiLineTextElement {
    input: Entity<TextInput>,
}

struct MultiPrepaintState {
    rows: Vec<MultiLineLayoutRow>,
    line_height: Pixels,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl IntoElement for MultiLineTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MultiLineTextElement {
    type RequestLayoutState = ();
    type PrepaintState = MultiPrepaintState;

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
        let line_count = {
            let inp = self.input.read(cx);
            if inp.content.is_empty() {
                1usize
            } else {
                inp.content.bytes().filter(|&b| b == b'\n').count() + 1
            }
        };
        let lh = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (lh * (line_count as f32)).max(lh).into();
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
        let font_size = style.font_size.to_pixels(window.rem_size());
        let lh = window.line_height();
        let is_empty = input.content.is_empty();

        let mut rows = Vec::new();
        let mut selections = Vec::new();
        let mut cursor = None;

        if is_empty {
            let ph = input.placeholder.clone();
            let run = TextRun {
                len: ph.len(),
                font: style.font(),
                color: tokens.fg_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(ph, font_size, &[run], None);
            rows.push(MultiLineLayoutRow {
                byte_start: 0,
                byte_end: 0,
                shaped,
            });
            cursor = Some(fill(
                Bounds::new(
                    point(bounds.left(), bounds.top() + px(1.0)),
                    size(px(1.5), (lh - px(2.0)).max(px(12.0))),
                ),
                tokens.primary,
            ));
        } else {
            let ranges = line_byte_ranges(&input.content);
            let cursor_off = input.cursor_offset();
            let sel_start = input.selected_range.start;
            let sel_end = input.selected_range.end;
            let has_sel = !input.selected_range.is_empty();

            for (ix, r) in ranges.into_iter().enumerate() {
                let slice = &input.content[r.start..r.end];
                let disp: SharedString = slice.to_string().into();
                let run = TextRun {
                    len: disp.len(),
                    font: style.font(),
                    color: tokens.fg,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(disp, font_size, &[run], None);
                let top = bounds.top() + lh * (ix as f32);

                if has_sel && sel_end > r.start && sel_start <= r.end {
                    let s_rel = sel_start.saturating_sub(r.start).min(r.end - r.start);
                    let e_rel = sel_end.saturating_sub(r.start).min(r.end - r.start);
                    let sx = shaped.x_for_index(s_rel);
                    let ex = if sel_end > r.end {
                        shaped.x_for_index(e_rel) + px(6.0)
                    } else {
                        shaped.x_for_index(e_rel)
                    };
                    if ex > sx {
                        selections.push(fill(
                            Bounds::from_corners(
                                point(bounds.left() + sx, top),
                                point(bounds.left() + ex, top + lh),
                            ),
                            tokens.primary_soft,
                        ));
                    }
                } else if !has_sel
                    && cursor.is_none()
                    && cursor_off >= r.start
                    && cursor_off <= r.end
                {
                    let cx_pos = shaped.x_for_index(cursor_off - r.start);
                    cursor = Some(fill(
                        Bounds::new(
                            point(bounds.left() + cx_pos, top + px(1.0)),
                            size(px(1.5), (lh - px(2.0)).max(px(12.0))),
                        ),
                        tokens.primary,
                    ));
                }

                rows.push(MultiLineLayoutRow {
                    byte_start: r.start,
                    byte_end: r.end,
                    shaped,
                });
            }
        }

        MultiPrepaintState {
            rows,
            line_height: lh,
            selections,
            cursor,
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
        for sel in prepaint.selections.drain(..) {
            window.paint_quad(sel);
        }
        let lh = prepaint.line_height;
        for (ix, row) in prepaint.rows.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + lh * (ix as f32));
            let _ = row.shaped.paint(origin, lh, window, cx);
        }
        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }
        let stored_rows = std::mem::take(&mut prepaint.rows);
        self.input.update(cx, |inp, _| {
            inp.multi_rows = stored_rows;
            inp.multi_line_height = lh;
            inp.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let t = self.tokens;
        let border = if focused {
            t.primary
        } else {
            t.hairline_strong
        };

        let mut outer = div()
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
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
            let unique_id =
                SharedString::from(format!("multiline-input-{}", cx.entity_id().as_u64()));
            return outer
                .id(unique_id)
                .h(px(self.height_px))
                .p(px(10.0))
                .overflow_scroll()
                .text_size(px(11.5))
                .line_height(px(17.0))
                .child(MultiLineTextElement { input: cx.entity() })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_word_and_line_navigation_helpers() {
        let s = "hello world-test foo";
        assert_eq!(prev_word_boundary(s, s.len()), 17);
        assert_eq!(prev_word_boundary(s, 17), 6);
        assert_eq!(next_word_boundary(s, 0), 5);
        assert_eq!(next_word_boundary(s, 5), 6);
        assert_eq!(word_range_at(s, 8), 6..16);

        let multi = "abc\ndefgh\ni";
        let ranges = line_byte_ranges(multi);
        assert_eq!(ranges, vec![0..3, 4..9, 10..11]);
        assert_eq!(move_cursor_vertical(multi, 2, 1), 6);
        assert_eq!(move_cursor_vertical(multi, 6, 1), 11);
        assert_eq!(move_cursor_vertical(multi, 6, -1), 2);
        assert_eq!(normalize_range(10, 4), (4, 10));
    }
}
