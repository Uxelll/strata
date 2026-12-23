//! `ebb review`: go through the drift and decide, item by item.

use crate::drift::{Scanner, Unit};
use crate::{clock, ui};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Undecided,
    Keep,
    Ignore,
}

#[derive(PartialEq, Debug)]
enum Key {
    Up,
    Down,
    Open,
    Choose(Choice),
    Apply,
    Quit,
}

struct Screen {
    rows: Vec<(Unit, Choice)>,
    cursor: usize,
}

/// Lets the user decide. `None` means they left without applying.
pub fn review(scanner: &Scanner, units: Vec<Unit>) -> io::Result<Option<Vec<(PathBuf, Choice)>>> {
    let mut screen = Screen { rows: units.into_iter().map(|u| (u, Choice::Undecided)).collect(), cursor: 0 };
    let _raw = RawTerminal::enter()?;
    loop {
        let (height, width) = size();
        print!("\x1b[H\x1b[2J{}", screen.render(height, width).replace('\n', "\r\n"));
        io::stdout().flush()?;
        match read_key()? {
            Some(Key::Quit) => return Ok(None),
            Some(Key::Apply) => return Ok(Some(screen.decisions())),
            Some(Key::Open) => screen.open(|path| scanner.expand(path)),
            Some(key) => screen.press(key),
            None => {}
        }
    }
}

impl Screen {
    fn press(&mut self, key: Key) {
        let last = self.rows.len().saturating_sub(1);
        match key {
            Key::Up => self.cursor = self.cursor.saturating_sub(1),
            Key::Down => self.cursor = (self.cursor + 1).min(last),
            Key::Choose(choice) => {
                if let Some(row) = self.rows.get_mut(self.cursor) {
                    row.1 = if row.1 == choice { Choice::Undecided } else { choice };
                    self.cursor = (self.cursor + 1).min(last);
                }
            }
            _ => {}
        }
    }

    /// Replaces a directory with its contents, to keep only part of it.
    fn open(&mut self, expand: impl Fn(&std::path::Path) -> Vec<Unit>) {
        let Some((unit, _)) = self.rows.get(self.cursor) else { return };
        let inside = if unit.is_dir { expand(&unit.path) } else { Vec::new() };
        if !inside.is_empty() {
            let rows = inside.into_iter().map(|u| (u, Choice::Undecided));
            self.rows.splice(self.cursor..=self.cursor, rows);
        }
    }

    fn decisions(self) -> Vec<(PathBuf, Choice)> {
        self.rows.into_iter().filter(|r| r.1 != Choice::Undecided).map(|(u, c)| (u.path, c)).collect()
    }

    fn render(&self, height: usize, width: usize) -> String {
        let count = |c| self.rows.iter().filter(|r| r.1 == c).count();
        let mut out = format!(
            "{}  gone after the next boot unless you keep it\n\n",
            ui::bold(&format!("{} items", self.rows.len()))
        );
        let visible = height.saturating_sub(5).max(1);
        let first = self.cursor.saturating_sub(visible / 2).min(self.rows.len().saturating_sub(visible));
        for (i, (unit, choice)) in self.rows.iter().enumerate().skip(first).take(visible) {
            let mark = match choice {
                Choice::Keep => ui::green("keep  "),
                Choice::Ignore => ui::dim("ignore"),
                Choice::Undecided => "  ·   ".into(),
            };
            let size = format!("{:>8}  {:>8}", ui::size(unit.extent.bytes), clock::ago(unit.extent.newest));
            let slash = if unit.is_dir { "/" } else { "" };
            let path = ui::fit(&format!("{}{slash}", unit.path.display()), width.saturating_sub(32));
            let path = if i == self.cursor { ui::invert(&path) } else { path };
            out += &format!("{mark}  {size}  {path}\n");
        }
        let summary = format!("{} to keep, {} to ignore", count(Choice::Keep), count(Choice::Ignore));
        out + &format!("\n{summary}   {}", ui::dim("k keep  i ignore  → open  ⏎ apply  q quit"))
    }
}

/// `None` for input that means nothing here.
fn parse_key(bytes: &[u8]) -> Option<Key> {
    Some(match bytes {
        b"\x1b[A" | b"\x1bOA" => Key::Up,
        b"\x1b[B" | b"\x1bOB" => Key::Down,
        b"\x1b[C" | b"\x1bOC" | b"o" => Key::Open,
        b"k" => Key::Choose(Choice::Keep),
        b"i" => Key::Choose(Choice::Ignore),
        b"\r" | b"\n" => Key::Apply,
        b"q" | b"\x1b" | b"\x03" => Key::Quit,
        _ => return None,
    })
}

fn read_key() -> io::Result<Option<Key>> {
    let mut buffer = [0u8; 16];
    match io::stdin().lock().read(&mut buffer)? {
        0 => Ok(Some(Key::Quit)),
        n => Ok(parse_key(&buffer[..n])),
    }
}

fn stty(args: &[&str]) -> io::Result<String> {
    let out = Command::new("stty").args(args).stdin(Stdio::inherit()).output()?;
    if !out.status.success() {
        return Err(io::Error::other("`ebb review` needs a terminal; try `ebb drift`"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().into())
}

fn size() -> (usize, usize) {
    let text = stty(&["size"]).unwrap_or_default();
    let mut n = text.split(' ').filter_map(|n| n.parse().ok()).filter(|n| *n > 0);
    (n.next().unwrap_or(24), n.next().unwrap_or(80))
}

/// Raw mode on the alternate screen, undone on drop.
struct RawTerminal(String);

impl RawTerminal {
    fn enter() -> io::Result<RawTerminal> {
        let saved = stty(&["-g"])?;
        stty(&["raw", "-echo"])?;
        print!("\x1b[?1049h\x1b[?25l");
        Ok(RawTerminal(saved))
    }
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        print!("\x1b[?25h\x1b[?1049l");
        let _ = io::stdout().flush();
        let _ = stty(&[&self.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Extent;

    fn unit(path: &str, is_dir: bool) -> Unit {
        Unit { path: path.into(), is_dir, extent: Extent { files: 1, bytes: 2048, newest: 0 } }
    }

    #[test]
    fn choosing_toggles_advances_and_opens() {
        let rows = [unit("/a", true), unit("/b", false)].map(|u| (u, Choice::Undecided)).to_vec();
        let mut s = Screen { rows, cursor: 0 };
        s.open(|_| vec![unit("/a/1", false), unit("/a/2", false)]);
        s.press(Key::Choose(Choice::Keep));
        s.press(Key::Choose(Choice::Ignore));
        s.press(Key::Up);
        s.press(Key::Choose(Choice::Ignore));
        assert!(s.render(24, 80).contains("1 to keep, 0 to ignore"));
        assert_eq!(s.decisions(), [("/a/1".into(), Choice::Keep)]);
    }

    #[test]
    fn long_lists_keep_the_cursor_visible() {
        let rows = (0..50).map(|i| (unit(&format!("/n{i}"), false), Choice::Undecided)).collect();
        let s = Screen { rows, cursor: 49 };
        let text = s.render(10, 80);
        assert!(text.contains("/n49") && !text.contains("/n10"));
        assert!(text.lines().count() <= 10);
    }
}
