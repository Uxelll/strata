//! Terminal Output Formatting, Color Policy (`NO_COLOR` / `STRATA_COLOR`),
//! Interactive Confirmation Prompts, and Advisory `flock` Concurrency Locks.

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;

extern "C" {
    fn isatty(fd: i32) -> i32;
    fn flock(fd: i32, operation: i32) -> i32;
    fn geteuid() -> u32;
}

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

impl ColorMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(ColorMode::Auto),
            "always" | "true" | "1" | "yes" => Some(ColorMode::Always),
            "never" | "false" | "0" | "no" => Some(ColorMode::Never),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Printer {
    pub color: bool,
    pub quiet: bool,
    pub verbose: bool,
    pub json: bool,
}

impl Printer {
    pub fn new(mode: ColorMode, quiet: bool, verbose: bool, json: bool) -> Self {
        let no_color_env = env::var_os("NO_COLOR")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        let is_tty = unsafe { isatty(1) == 1 };
        let color = match mode {
            ColorMode::Always => true,
            ColorMode::Never => false,
            ColorMode::Auto => !no_color_env && is_tty && !json,
        };
        Self {
            color,
            quiet,
            verbose,
            json,
        }
    }

    pub fn bold(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[1m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn dim(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[2m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn cyan(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[36m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn green(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[32m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn yellow(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[33m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn red(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[31m{}\x1b[0m", s)
        } else {
            s.to_string()
        }
    }

    pub fn header(&self, title: &str) {
        if !self.quiet && !self.json {
            println!("\n{} {}", self.cyan("=="), self.bold(title));
        }
    }

    pub fn info(&self, msg: &str) {
        if !self.quiet && !self.json {
            println!("{} {}", self.cyan("::"), msg);
        }
    }

    pub fn ok(&self, msg: &str) {
        if !self.quiet && !self.json {
            println!("{} {}", self.green("✓"), msg);
        }
    }

    pub fn warn(&self, msg: &str) {
        if !self.json {
            eprintln!("{} {}", self.yellow("warning:"), msg);
        }
    }

    pub fn error(&self, msg: &str) {
        if !self.json {
            eprintln!("{} {}", self.red("error:"), msg);
        }
    }

    pub fn debug(&self, msg: &str) {
        if self.verbose && !self.quiet && !self.json {
            eprintln!("{} {}", self.dim("[debug]"), self.dim(msg));
        }
    }
}

pub fn is_root() -> bool {
    unsafe { geteuid() == 0 }
}

pub fn is_stdin_tty() -> bool {
    unsafe { isatty(0) == 1 }
}

pub fn confirm(prompt: &str, default_yes: bool, auto_yes: bool) -> bool {
    if auto_yes {
        return true;
    }
    if !is_stdin_tty() {
        return default_yes;
    }
    let suffix = if default_yes { "[Y/n]" } else { "[y/N]" };
    print!("{} {}: ", prompt, suffix);
    let _ = io::stdout().flush();
    let stdin = io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        return false;
    }
    let trimmed = line.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        default_yes
    } else {
        matches!(trimmed.as_str(), "y" | "yes")
    }
}

pub fn prompt_line(prompt: &str, default_val: Option<&str>) -> io::Result<String> {
    match default_val {
        Some(d) if !d.is_empty() => print!("{} [{}]: ", prompt, d),
        _ => print!("{}: ", prompt),
    }
    io::stdout().flush()?;
    let stdin = io::stdin();
    let mut line = String::new();
    stdin.lock().read_line(&mut line)?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        Ok(default_val.unwrap_or("").to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

pub struct FileLock {
    _file: File,
}

impl FileLock {
    pub fn acquire(path: &Path, non_blocking: bool) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("failed to open lock file {}: {}", path.display(), e))?;
        let flags = if non_blocking {
            LOCK_EX | LOCK_NB
        } else {
            LOCK_EX
        };
        let rc = unsafe { flock(file.as_raw_fd(), flags) };
        if rc != 0 {
            return Err(format!(
                "another strata operation holds the lock on {}",
                path.display()
            ));
        }
        Ok(Self { _file: file })
    }
}
