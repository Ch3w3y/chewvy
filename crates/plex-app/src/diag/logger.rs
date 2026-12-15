//! The binary's `log` sink: stderr (as before) and, when opened, the rotated
//! log file. Every record is redacted ([`super::redact`]) and flattened before
//! it is written to either.

use std::cell::Cell;
use std::sync::Mutex;

use super::file_log::{now_utc, RotatingLog};
use super::redact::redact;

/// The longest record written; a runaway `Debug` dump is cut here.
const MAX_RECORD: usize = 16 * 1024;

thread_local! {
    /// Set while this thread is inside [`Logger::log`]. A panic raised in
    /// there would make the panic hook log again and wait forever on the file
    /// lock this thread already holds; the nested record skips the file.
    static IN_LOGGER: Cell<bool> = const { Cell::new(false) };
}

/// Stderr plus an optional file.
pub struct Logger {
    pub(super) file: Mutex<Option<RotatingLog>>,
}

impl Logger {
    /// Append one already-rendered text block to the file only (the crash
    /// report, which the default panic hook also prints to stderr).
    pub(super) fn write_file(&self, text: &str) {
        if IN_LOGGER.with(Cell::get) {
            return;
        }
        if let Ok(mut file) = self.file.lock() {
            if let Some(log) = file.as_mut() {
                for line in text.lines() {
                    let _ = log.write_line(line);
                }
                log.flush();
            }
        }
    }
}

/// Make a record safe to put on one log line: credentials redacted, control
/// characters inert, continuation lines indented so a message can never forge
/// a record of its own, and the length bounded.
#[must_use]
pub fn render(message: &str) -> String {
    let redacted = redact(message);
    let mut out = String::with_capacity(redacted.len().min(MAX_RECORD));
    for c in redacted.chars() {
        if out.len() >= MAX_RECORD {
            out.push('…');
            break;
        }
        match c {
            '\n' => out.push_str("\n    "),
            '\r' => {}
            '\t' => out.push(' '),
            c if c.is_control() => out.push('?'),
            c => out.push(c),
        }
    }
    out
}

impl log::Log for Logger {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        // zbus logs every D-Bus frame at info; only its warnings are useful.
        if meta.target().starts_with("zbus") && meta.level() > log::Level::Warn {
            return false;
        }
        meta.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let nested = IN_LOGGER.with(|flag| flag.replace(true));
        let text = render(&record.args().to_string());
        eprintln!("LOG {} {}", record.level(), text);
        if !nested {
            if let Ok(mut file) = self.file.lock() {
                if let Some(log) = file.as_mut() {
                    let line = format!(
                        "{} {:<5} {} {}",
                        now_utc(),
                        record.level(),
                        record.target(),
                        text
                    );
                    let _ = log.write_line(&line);
                    // Warnings and errors reach the disk at once: they are
                    // what a crash report needs.
                    if record.level() <= log::Level::Warn {
                        log.flush();
                    }
                }
            }
        }
        IN_LOGGER.with(|flag| flag.set(nested));
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            if let Some(log) = file.as_mut() {
                log.flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rendered_record_cannot_forge_a_line_or_leak_a_token() {
        let out = render("first\nERROR fake record X-Plex-Token=abc123 \u{1b}[31m");
        assert_eq!(
            out,
            format!(
                "first\n    ERROR fake record X-Plex-Token={} ?[31m",
                plex_core::secret::REDACTED
            )
        );
    }

    #[test]
    fn a_huge_record_is_cut() {
        let out = render(&"y".repeat(MAX_RECORD * 2));
        assert!(out.len() <= MAX_RECORD + '…'.len_utf8());
        assert!(out.ends_with('…'));
    }
}
