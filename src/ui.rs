//! Plain terminal output: colour when it is a terminal, aligned columns.

use std::io::IsTerminal;
use std::sync::OnceLock;

fn paint(code: &str, text: &str) -> String {
    static COLOUR: OnceLock<bool> = OnceLock::new();
    let on = COLOUR.get_or_init(|| std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none());
    if *on { format!("\x1b[{code}m{text}\x1b[0m") } else { text.into() }
}

pub fn bold(t: &str) -> String {
    paint("1", t)
}
pub fn dim(t: &str) -> String {
    paint("2", t)
}
pub fn green(t: &str) -> String {
    paint("32", t)
}
pub fn yellow(t: &str) -> String {
    paint("33", t)
}
pub fn invert(t: &str) -> String {
    paint("7", t)
}

pub fn size(bytes: u64) -> String {
    let (mut value, mut unit) = (bytes as f64, "B");
    for next in ["K", "M", "G", "T"] {
        if value < 1000.0 {
            break;
        }
        (value, unit) = (value / 1024.0, next);
    }
    if unit == "B" || value >= 10.0 { format!("{value:.0}{unit}") } else { format!("{value:.1}{unit}") }
}

/// Shortens from the left: the end of a path says the most. Control characters
/// are replaced, since file names may contain terminal escapes.
pub fn fit(text: &str, width: usize) -> String {
    let clean: Vec<char> = text.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    if clean.len() <= width {
        return clean.into_iter().collect();
    }
    let tail = &clean[clean.len() - width.saturating_sub(1)..];
    std::iter::once('…').chain(tail.iter().copied()).collect()
}

/// Prints left-aligned columns. The last one is not padded.
pub fn table(header: &[&str], rows: &[Vec<String>]) {
    let width =
        |i: usize| rows.iter().map(|r| r[i].chars().count()).chain([header[i].len()]).max().unwrap_or(0);
    let widths: Vec<usize> = (0..header.len()).map(width).collect();
    let line = |cells: Vec<&str>| {
        let mut out = String::new();
        for (cell, w) in cells.iter().zip(&widths) {
            out += &format!("{}{}  ", cell, " ".repeat(w - cell.chars().count()));
        }
        out.trim_end().to_string()
    };
    println!("{}", dim(&line(header.to_vec())));
    for row in rows {
        println!("{}", line(row.iter().map(String::as_str).collect()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_fitting() {
        assert_eq!((size(999), size(1024), size(5 << 20)), ("999B".into(), "1.0K".into(), "5.0M".into()));
        assert_eq!(fit("/a/long/path", 5), "…path");
        assert_eq!(fit("a\x1b[2J", 10), "a?[2J");
    }
}
