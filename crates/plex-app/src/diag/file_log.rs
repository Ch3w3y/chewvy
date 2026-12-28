//! A size-capped, rotated log file.
//!
//! A GUI build on Windows has no console, so without a file every log record
//! (a failed GL setup, a server that would not answer) is lost. Each run
//! starts a fresh `chewvy.log`; the earlier ones are kept as `chewvy.1.log`
//! (newest) up to `chewvy.<keep-1>.log`, and a run that writes more than the
//! cap rotates mid-run the same way, so the folder never holds more than
//! `keep * max_bytes`.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The live log's file name stem.
const STEM: &str = "chewvy";

/// The file name of generation `n`: 0 is the live log.
#[must_use]
pub fn generation_name(n: usize) -> String {
    if n == 0 {
        format!("{STEM}.log")
    } else {
        format!("{STEM}.{n}.log")
    }
}

/// Shift every generation one older, dropping the one past `keep`.
/// Errors are ignored: a log that cannot rotate (another running copy holds
/// it open on Windows) is appended to instead.
pub fn rotate(dir: &Path, keep: usize) {
    let keep = keep.max(1);
    let _ = std::fs::remove_file(dir.join(generation_name(keep - 1)));
    for n in (0..keep - 1).rev() {
        let from = dir.join(generation_name(n));
        if from.exists() {
            let _ = std::fs::rename(&from, dir.join(generation_name(n + 1)));
        }
    }
}

/// The open log file and how much it holds.
pub struct RotatingLog {
    dir: PathBuf,
    max_bytes: u64,
    keep: usize,
    file: Option<File>,
    written: u64,
}

impl RotatingLog {
    /// Create `dir`, move the previous run's log aside and open a new one.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the file cannot be opened.
    pub fn open(dir: &Path, max_bytes: u64, keep: usize) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        rotate(dir, keep);
        let mut log = Self {
            dir: dir.to_owned(),
            max_bytes: max_bytes.max(1024),
            keep: keep.max(1),
            file: None,
            written: 0,
        };
        log.reopen()?;
        Ok(log)
    }

    /// The live log's path.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join(generation_name(0))
    }

    fn reopen(&mut self) -> std::io::Result<()> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path())?;
        self.written = file.metadata().map_or(0, |m| m.len());
        self.file = Some(file);
        Ok(())
    }

    /// Append one line (a newline is added), rotating first when it would
    /// take the file past its cap.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        let len = line.len() as u64 + 1;
        if self.written > 0 && self.written + len > self.max_bytes {
            // Windows will not rename a file this process holds open.
            self.file = None;
            rotate(&self.dir, self.keep);
            self.reopen()?;
        }
        let file = match self.file.as_mut() {
            Some(file) => file,
            None => {
                self.reopen()?;
                self.file
                    .as_mut()
                    .ok_or_else(|| std::io::Error::other("log file not open"))?
            }
        };
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        self.written += len;
        Ok(())
    }

    /// Push buffered bytes to disk.
    pub fn flush(&mut self) {
        if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
    }
}

/// `seconds` since the Unix epoch as `YYYY-MM-DDTHH:MM:SS.mmmZ` (UTC), without
/// a date crate: days to civil date by Howard Hinnant's algorithm.
#[must_use]
pub fn utc_timestamp(seconds: u64, millis: u32) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rem = seconds % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{millis:03}Z")
}

/// The current time as [`utc_timestamp`] renders it.
#[must_use]
pub fn now_utc() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    utc_timestamp(now.as_secs(), now.subsec_millis())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "chewvy-diag-{name}-{}-{}",
            std::process::id(),
            now_utc().replace([':', '.'], "")
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn each_open_starts_a_new_file_and_keeps_only_the_last_few() {
        let dir = scratch("runs");
        for run in 0..6 {
            let mut log = RotatingLog::open(&dir, 1024 * 1024, 3).unwrap();
            log.write_line(&format!("run {run}")).unwrap();
        }
        assert_eq!(files(&dir), ["chewvy.1.log", "chewvy.2.log", "chewvy.log"]);
        let live = std::fs::read_to_string(dir.join("chewvy.log")).unwrap();
        assert_eq!(live, "run 5\n");
        let older = std::fs::read_to_string(dir.join("chewvy.2.log")).unwrap();
        assert_eq!(older, "run 3\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_file_rotates_mid_run_and_the_folder_stays_bounded() {
        let dir = scratch("cap");
        let mut log = RotatingLog::open(&dir, 1024, 4).unwrap();
        let line = "x".repeat(100);
        for _ in 0..200 {
            log.write_line(&line).unwrap();
        }
        log.flush();
        assert_eq!(files(&dir).len(), 4);
        let total: u64 = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.metadata().unwrap().len())
            .sum();
        assert!(total <= 4 * 1024, "{total}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timestamps_are_utc_civil_dates() {
        assert_eq!(utc_timestamp(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(utc_timestamp(951_782_400, 7), "2000-02-29T00:00:00.007Z");
        assert_eq!(
            utc_timestamp(1_797_292_800 + 3661, 999),
            "2026-12-15T01:01:01.999Z"
        );
    }
}
