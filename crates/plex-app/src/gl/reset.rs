//! Noticing that the graphics driver reset the window's GL context, and what
//! the window host does about a present that keeps failing.
//!
//! A Windows driver timeout (TDR), a driver update, a GPU switch on a hybrid
//! laptop or some remote-desktop transitions reset the GPU. A context created
//! with `LOSE_CONTEXT_ON_RESET` robustness then reports the reset through
//! `glGetGraphicsResetStatus` instead of crashing, and every later GL call on
//! it is a no-op. glow 0.17 loads that entry point but does not expose it, so
//! it is resolved here through the same `get_proc_address` the window uses.

use std::ffi::{c_void, CStr};
use std::time::{Duration, Instant};

/// `GL_NO_ERROR`.
const GL_NO_ERROR: u32 = 0;
/// `GL_GUILTY_CONTEXT_RESET` (`glcorearb.h`).
const GL_GUILTY_CONTEXT_RESET: u32 = 0x8253;
/// `GL_INNOCENT_CONTEXT_RESET`.
const GL_INNOCENT_CONTEXT_RESET: u32 = 0x8254;
/// `GL_UNKNOWN_CONTEXT_RESET`.
const GL_UNKNOWN_CONTEXT_RESET: u32 = 0x8255;

/// What `glGetGraphicsResetStatus` said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetStatus {
    /// No reset; or the context cannot report one.
    None,
    /// The driver reset the GPU and this context is lost. `cause` is the
    /// driver's own word for whose fault it was.
    Lost {
        /// `guilty`, `innocent` or `unknown`.
        cause: &'static str,
    },
}

/// Map a raw `glGetGraphicsResetStatus` answer. Values outside the spec are
/// treated as "lost, cause unknown": a driver that answers with anything but
/// `GL_NO_ERROR` is not one to keep drawing with.
#[must_use]
pub fn classify(raw: u32) -> ResetStatus {
    match raw {
        GL_NO_ERROR => ResetStatus::None,
        GL_GUILTY_CONTEXT_RESET => ResetStatus::Lost { cause: "guilty" },
        GL_INNOCENT_CONTEXT_RESET => ResetStatus::Lost { cause: "innocent" },
        GL_UNKNOWN_CONTEXT_RESET => ResetStatus::Lost { cause: "unknown" },
        _ => ResetStatus::Lost { cause: "unknown" },
    }
}

type GetResetStatus = unsafe extern "system" fn() -> u32;

/// The resolved `glGetGraphicsResetStatus*` of one context, when it has one.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResetProbe {
    get_status: Option<GetResetStatus>,
}

impl ResetProbe {
    /// Resolve the entry point for the context `gl` describes, through
    /// `lookup` (the window's `get_proc_address`), with that context current.
    ///
    /// Only names the context advertises are looked up: on WGL a pointer for
    /// an extension the context does not have is not guaranteed to be null.
    pub fn resolve(gl: &glow::Context, mut lookup: impl FnMut(&CStr) -> *const c_void) -> Self {
        use glow::HasContext as _;
        let version = gl.version();
        let core = if version.is_embedded {
            (version.major, version.minor) >= (3, 2)
        } else {
            (version.major, version.minor) >= (4, 5)
        };
        let has = |name: &str| gl.supported_extensions().contains(name);
        let khr = has("GL_KHR_robustness");
        // KHR_robustness names the entry point without a suffix on desktop GL
        // and with `KHR` on GLES.
        let candidates: [(bool, &CStr); 4] = [
            (
                core || (khr && !version.is_embedded),
                c"glGetGraphicsResetStatus",
            ),
            (khr && version.is_embedded, c"glGetGraphicsResetStatusKHR"),
            (has("GL_ARB_robustness"), c"glGetGraphicsResetStatusARB"),
            (has("GL_EXT_robustness"), c"glGetGraphicsResetStatusEXT"),
        ];
        let get_status = candidates
            .iter()
            .filter(|(advertised, _)| *advertised)
            .find_map(|(_, name)| {
                let ptr = lookup(name);
                // Some drivers answer a failed lookup with -1 or a small
                // integer rather than null (the same guard glow applies).
                let addr = ptr as usize;
                if addr < 8 || addr == usize::MAX {
                    return None;
                }
                // SAFETY: `ptr` is the driver's address for a GL entry point
                // whose C prototype is `GLenum (APIENTRY *)(void)`; APIENTRY is
                // `__stdcall` on 32-bit Windows and the C ABI elsewhere, which is
                // exactly what `extern "system"` names.
                Some(unsafe { std::mem::transmute::<*const c_void, GetResetStatus>(ptr) })
            });
        Self { get_status }
    }

    /// `true` when this context can report a reset at all.
    #[must_use]
    pub fn available(&self) -> bool {
        self.get_status.is_some()
    }

    /// Ask the driver whether the context (current on this thread) was reset.
    #[must_use]
    pub fn status(&self) -> ResetStatus {
        match self.get_status {
            // SAFETY: resolved for the context that is current on this thread
            // (the window host's only context in label mode); the call takes no
            // arguments and touches no memory of ours.
            Some(get_status) => classify(unsafe { get_status() }),
            None => ResetStatus::None,
        }
    }
}

/// What to do after a failed `swap_buffers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwapVerdict {
    /// Skip this frame and try again shortly (`retry_in`).
    Retry {
        /// How long to wait before the next attempt.
        retry_in: Duration,
        /// Recreate the window surface before that attempt.
        rebuild_surface: bool,
    },
    /// Stop: tell the user and close.
    GiveUp,
}

/// Consecutive failed presents before the window surface is recreated once.
const REBUILD_AFTER: u32 = 3;
/// How long presents may keep failing, with the surface already rebuilt,
/// before the window gives up. Long enough to ride out a display-mode or
/// monitor change, short enough that a dead window does not linger.
const GIVE_UP_AFTER: Duration = Duration::from_secs(10);
/// First retry delay; doubled per failure up to [`MAX_RETRY`].
const FIRST_RETRY: Duration = Duration::from_millis(50);
const MAX_RETRY: Duration = Duration::from_secs(1);

/// The record of presents failing in a row.
#[derive(Debug, Default)]
pub struct SwapFailures {
    consecutive: u32,
    since: Option<Instant>,
    rebuilt: bool,
}

impl SwapFailures {
    /// A present went through: forget earlier failures.
    pub fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Failures in a row so far.
    #[must_use]
    pub fn consecutive(&self) -> u32 {
        self.consecutive
    }

    /// Record a failed present at `now` with the context's reset `status`.
    ///
    /// A lost context cannot be presented with again, so it ends the run at
    /// once. Anything else is treated as transient (surface invalidated by a
    /// monitor or mode change): retried with back-off, the surface recreated
    /// once, and only given up on after [`GIVE_UP_AFTER`] of nothing but
    /// failures.
    pub fn failed(&mut self, now: Instant, status: ResetStatus) -> SwapVerdict {
        if matches!(status, ResetStatus::Lost { .. }) {
            return SwapVerdict::GiveUp;
        }
        self.consecutive = self.consecutive.saturating_add(1);
        let since = *self.since.get_or_insert(now);
        if self.rebuilt && now.saturating_duration_since(since) >= GIVE_UP_AFTER {
            return SwapVerdict::GiveUp;
        }
        let rebuild_surface = !self.rebuilt && self.consecutive >= REBUILD_AFTER;
        if rebuild_surface {
            self.rebuilt = true;
        }
        let shift = self.consecutive.saturating_sub(1).min(5);
        let retry_in = FIRST_RETRY.saturating_mul(1 << shift).min(MAX_RETRY);
        SwapVerdict::Retry {
            retry_in,
            rebuild_surface,
        }
    }
}

/// The user-facing text for a window whose graphics stopped working while the
/// app was running (as opposed to [`super::support::graphics_failure_text`],
/// which is about a display Chewvy could not start on).
#[must_use]
pub fn lost_graphics_text(underlying: &str) -> String {
    format!(
        "Chewvy's window stopped being able to draw: the graphics driver reset or the display \
         changed in a way the window could not recover from. Playback was stopped. Start Chewvy \
         again; if this keeps happening, update your graphics driver. Underlying error: \
         {underlying}"
    )
}

#[cfg(test)]
mod tests {
    use super::{classify, lost_graphics_text, ResetStatus, SwapFailures, SwapVerdict};
    use std::time::{Duration, Instant};

    #[test]
    fn reset_codes_map_to_lost() {
        assert_eq!(classify(0), ResetStatus::None);
        assert_eq!(classify(0x8253), ResetStatus::Lost { cause: "guilty" });
        assert_eq!(classify(0x8254), ResetStatus::Lost { cause: "innocent" });
        assert_eq!(classify(0x8255), ResetStatus::Lost { cause: "unknown" });
        assert_eq!(classify(0x1234), ResetStatus::Lost { cause: "unknown" });
    }

    #[test]
    fn a_lost_context_gives_up_at_once() {
        let mut failures = SwapFailures::default();
        let lost = ResetStatus::Lost { cause: "innocent" };
        assert_eq!(failures.failed(Instant::now(), lost), SwapVerdict::GiveUp);
    }

    #[test]
    fn transient_failures_back_off_rebuild_once_then_give_up() {
        let mut failures = SwapFailures::default();
        let start = Instant::now();
        let none = ResetStatus::None;
        let verdict = |f: &mut SwapFailures, after_ms: u64| {
            f.failed(start + Duration::from_millis(after_ms), none)
        };
        assert_eq!(
            verdict(&mut failures, 0),
            SwapVerdict::Retry {
                retry_in: Duration::from_millis(50),
                rebuild_surface: false
            }
        );
        assert_eq!(
            verdict(&mut failures, 60),
            SwapVerdict::Retry {
                retry_in: Duration::from_millis(100),
                rebuild_surface: false
            }
        );
        assert_eq!(
            verdict(&mut failures, 200),
            SwapVerdict::Retry {
                retry_in: Duration::from_millis(200),
                rebuild_surface: true
            }
        );
        // The surface is rebuilt only once.
        for at in [500, 1_000, 5_000, 9_999] {
            match verdict(&mut failures, at) {
                SwapVerdict::Retry {
                    retry_in,
                    rebuild_surface,
                } => {
                    assert!(!rebuild_surface);
                    assert!(retry_in <= Duration::from_secs(1));
                }
                SwapVerdict::GiveUp => panic!("gave up too early at {at} ms"),
            }
        }
        assert_eq!(verdict(&mut failures, 10_000), SwapVerdict::GiveUp);
    }

    #[test]
    fn a_success_forgets_earlier_failures() {
        let mut failures = SwapFailures::default();
        let start = Instant::now();
        for _ in 0..5 {
            let _ = failures.failed(start, ResetStatus::None);
        }
        failures.succeeded();
        assert_eq!(failures.consecutive(), 0);
        assert_eq!(
            failures.failed(start + Duration::from_secs(60), ResetStatus::None),
            SwapVerdict::Retry {
                retry_in: Duration::from_millis(50),
                rebuild_surface: false
            }
        );
    }

    #[test]
    fn the_lost_text_says_what_happened_and_what_to_do() {
        let text = lost_graphics_text("swap_buffers failed: context lost");
        assert!(text.contains("graphics driver"), "{text}");
        assert!(text.contains("Start Chewvy again"), "{text}");
        assert!(text.ends_with("context lost"), "{text}");
    }
}
