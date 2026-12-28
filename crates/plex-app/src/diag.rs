//! Diagnostics: where the app's logs and crash reports go.
//!
//! * [`init`] installs the `log` sink: stderr as before, plus a size-capped,
//!   rotated file in [`log_dir`] (a release build on Windows has no console,
//!   so the file is the only record a user can attach to a bug report).
//!   Every line passes through [`redact`] before it is written anywhere.
//! * [`crash::install`] adds the panic hook (backtrace to the log and to a
//!   crash report; a message box on Windows when the main thread panics).
//! * [`supervise`] keeps a long-lived thread's body running across panics.
//! * [`attach_parent_console`] gives the command-line modes of the Windows
//!   GUI-subsystem build the terminal they were started from.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[path = "diag/crash.rs"]
pub mod crash;
#[path = "diag/file_log.rs"]
pub mod file_log;
#[path = "diag/logger.rs"]
mod logger;
#[path = "diag/redact.rs"]
mod redact;
#[path = "diag/supervise.rs"]
pub mod supervise;

pub use logger::render;
pub use redact::redact;
pub use supervise::{supervise, Ended, RestartBudget};

/// One log file's cap; with [`KEEP_LOGS`] the folder stays under 20 MiB.
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
/// Log files kept: this run's and the four before it.
const KEEP_LOGS: usize = 5;
/// Overrides [`log_dir`] (a portable install, a test run).
const LOG_DIR_VAR: &str = "CHEWVY_LOG_DIR";

static LOGGER: OnceLock<logger::Logger> = OnceLock::new();

/// What [`init`] sets up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Also write the rotated log file.
    pub file: bool,
    /// A panic on the main thread shows a dialog (Windows; the GUI run).
    pub dialog: bool,
}

/// Install the logger and the panic hook. Answers the live log file's path
/// when one was opened.
///
/// The level is `info` unless `RUST_LOG` names another
/// (`debug|trace|info|warn|error|off`; an unparsable value keeps `info`).
pub fn init(options: Options) -> Option<PathBuf> {
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|v| v.trim().parse::<log::LevelFilter>().ok())
        .unwrap_or(log::LevelFilter::Info);
    let opened = if options.file {
        log_dir().and_then(|dir| {
            file_log::RotatingLog::open(&dir, MAX_LOG_BYTES, KEEP_LOGS)
                .inspect_err(|e| eprintln!("chewvy: no log file in {}: {e}", dir.display()))
                .ok()
        })
    } else {
        None
    };
    let path = opened.as_ref().map(file_log::RotatingLog::path);
    let logger = LOGGER.get_or_init(|| logger::Logger {
        file: Mutex::new(None),
    });
    if let Ok(mut file) = logger.file.lock() {
        if opened.is_some() {
            *file = opened;
        }
    }
    // Only one logger may be installed per process.
    let installed = log::set_logger(logger).is_ok();
    log::set_max_level(level);
    crash::install(options.dialog);
    if installed {
        log::info!(
            "Chewvy {} on {} {}; log level {level}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
    }
    path
}

/// Push buffered log lines to disk (before the process exits).
pub fn flush() {
    log::logger().flush();
}

/// Where logs and crash reports are written: `%LOCALAPPDATA%\chewvy\logs` on
/// Windows, `~/Library/Logs/chewvy` on macOS, `$XDG_STATE_HOME/chewvy/logs`
/// (default `~/.local/state`) elsewhere; `CHEWVY_LOG_DIR` overrides all.
#[must_use]
pub fn log_dir() -> Option<PathBuf> {
    log_dir_from(&|name| std::env::var_os(name))
}

/// [`log_dir`] with the environment given.
#[must_use]
pub fn log_dir_from(env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let var = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = var(LOG_DIR_VAR) {
        return Some(dir);
    }
    if cfg!(windows) {
        return var("LOCALAPPDATA").map(|base| base.join("chewvy").join("logs"));
    }
    if cfg!(target_os = "macos") {
        return var("HOME").map(|home| home.join("Library").join("Logs").join("chewvy"));
    }
    var("XDG_STATE_HOME")
        .or_else(|| var("HOME").map(|home| home.join(".local").join("state")))
        .map(|base| base.join("chewvy").join("logs"))
}

/// Connect stdout/stderr to the console of the process that started this
/// one, when there is one. The release build on Windows is a GUI-subsystem
/// program, which gets no console of its own; its command-line modes
/// (`--capture`, `--diagnose-servers`, `--help`, the smoke modes) call this
/// so their output still reaches the terminal. A redirected stream (`> file`)
/// keeps its handle. Answers whether a console was attached; does nothing
/// elsewhere.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "AttachConsole is a Win32 call with no safe wrapper in windows-sys"
)]
pub fn attach_parent_console() -> bool {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: AttachConsole takes a process id by value and touches no memory
    // of ours; failure (no parent console, already attached) is a 0 return.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
}

/// See the Windows version: other systems keep their terminal anyway.
#[cfg(not(windows))]
pub fn attach_parent_console() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_override_wins_and_empty_values_are_ignored() {
        let env = |name: &str| match name {
            "CHEWVY_LOG_DIR" => Some("/tmp/chewvy-logs".into()),
            _ => Some("/home/u".into()),
        };
        assert_eq!(log_dir_from(&env), Some(PathBuf::from("/tmp/chewvy-logs")));
        let empty = |name: &str| match name {
            "CHEWVY_LOG_DIR" | "XDG_STATE_HOME" => Some("".into()),
            _ => Some("/home/u".into()),
        };
        let dir = log_dir_from(&empty);
        assert!(dir.is_some_and(
            |d| d.starts_with("/home/u") && d.ends_with("logs") || d.ends_with("chewvy")
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_logs_live_in_the_state_dir() {
        let env = |name: &str| match name {
            "XDG_STATE_HOME" => Some("/s".into()),
            "HOME" => Some("/home/u".into()),
            _ => None,
        };
        assert_eq!(log_dir_from(&env), Some(PathBuf::from("/s/chewvy/logs")));
        let home = |name: &str| (name == "HOME").then(|| "/home/u".into());
        assert_eq!(
            log_dir_from(&home),
            Some(PathBuf::from("/home/u/.local/state/chewvy/logs"))
        );
    }
}
