//! The panic hook: every panic, on any thread, is written with its backtrace
//! to the log and to a crash report of its own, so a crash on a machine
//! without a console still leaves something to attach to a bug report. A
//! panic on the main thread ends the app, so on Windows it also says so in a
//! message box instead of the window vanishing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::file_log::now_utc;
use super::logger::render;

/// Crash reports kept in the log folder; older ones are removed.
const KEEP_CRASHES: usize = 10;
/// Whether a panic on the main thread shows a dialog (the GUI run only).
static DIALOG: AtomicBool = AtomicBool::new(false);
/// Only the first fatal panic gets a dialog.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// The text a crash report holds, already redacted.
#[must_use]
pub fn report(thread: &str, message: &str, location: &str, backtrace: &str) -> String {
    render(&format!(
        "Chewvy {} crashed: thread '{thread}' panicked at {location}\n{message}\n\nbacktrace:\n{backtrace}",
        env!("CARGO_PKG_VERSION"),
    ))
}

/// The panic's own message, whichever of the two payload types it carries.
fn payload(info: &std::panic::PanicHookInfo<'_>) -> String {
    info.payload_as_str()
        .map_or_else(|| "(no message)".to_owned(), str::to_owned)
}

/// Install the hook. With `dialog`, a panic on the main thread is also shown
/// in a Windows message box naming the crash report.
pub fn install(dialog: bool) {
    DIALOG.store(dialog, Ordering::Relaxed);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let current = std::thread::current();
        let thread = current.name().unwrap_or("unnamed").to_owned();
        let location = info
            .location()
            .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let text = report(&thread, &payload(info), &location, &backtrace);
        let saved = super::log_dir().and_then(|dir| save(&dir, &text));
        if let Some(logger) = super::LOGGER.get() {
            logger.write_file(&text);
        }
        if thread == "main"
            && DIALOG.load(Ordering::Relaxed)
            && !SHOWN.swap(true, Ordering::Relaxed)
        {
            show(saved.as_deref());
        }
        previous(info);
    }));
}

/// Write `text` to a new crash report in `dir` and prune old ones.
fn save(dir: &Path, text: &str) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let name = format!(
        "crash-{}-{}.txt",
        now_utc().replace([':', '.'], "-"),
        std::process::id()
    );
    let path = dir.join(name);
    std::fs::write(&path, text).ok()?;
    prune(dir, KEEP_CRASHES);
    Some(path)
}

/// Keep the newest `keep` crash reports (their names sort by time).
pub fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut crashes: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("crash-") && name.ends_with(".txt"))
        })
        .collect();
    crashes.sort();
    let surplus = crashes.len().saturating_sub(keep);
    for old in crashes.into_iter().take(surplus) {
        let _ = std::fs::remove_file(old);
    }
}

/// The words of the dialog, naming where the report went.
#[must_use]
pub fn dialog_text(saved: Option<&Path>) -> String {
    let place = saved.map_or_else(
        || "No crash report could be saved.".to_owned(),
        |path| format!("A crash report was saved to:\n{}", path.display()),
    );
    format!(
        "Chewvy stopped because of an unexpected error.\n\n{place}\n\n\
         Please attach it when you report the problem."
    )
}

fn show(saved: Option<&Path>) {
    #[cfg(windows)]
    crate::gl::support::report_graphics_failure(&dialog_text(saved));
    #[cfg(not(windows))]
    let _ = saved;
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_the_thread_and_place_and_hides_secrets() {
        let text = report(
            "plex-worker",
            "bad answer from https://h/?X-Plex-Token=s3cr3t",
            "src/watch.rs:1:2",
            "0: frame",
        );
        assert!(text.contains("thread 'plex-worker' panicked at src/watch.rs:1:2"));
        assert!(text.contains("0: frame"));
        assert!(!text.contains("s3cr3t"));
    }

    #[test]
    fn only_the_newest_crash_reports_are_kept() {
        let dir = std::env::temp_dir().join(format!("chewvy-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..5 {
            std::fs::write(dir.join(format!("crash-2026-0{n}.txt")), "x").unwrap();
        }
        std::fs::write(dir.join("chewvy.log"), "keep").unwrap();
        prune(&dir, 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["chewvy.log", "crash-2026-03.txt", "crash-2026-04.txt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dialog_names_the_report() {
        let text = dialog_text(Some(Path::new("C:/logs/crash-1.txt")));
        assert!(text.contains("C:/logs/crash-1.txt"));
        assert!(dialog_text(None).contains("No crash report"));
    }
}
