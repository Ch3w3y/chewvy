//! When the app window paints, and how often.
//!
//! Two cases where painting at egui's requested rate is pure waste:
//!
//! * **Hidden.** A minimised window has a 0x0 client area (Windows reports
//!   `Resized(0, 0)` and `IsIconic`), and while something plays egui asks for
//!   a repaint every frame. Painting then is a busy loop of clears and
//!   `SwapBuffers` that nobody sees, and a 0x0 frame handed to mpv's render
//!   API is an error. The app's *logic* still has to run while hidden (the
//!   next episode, the progress a server is told), which the host's
//!   undrawn-frame grace already does without a frame.
//! * **Playing in the HDR window.** mpv's own window shows the picture; the
//!   app window behind it only shows a status panel, so it does not need the
//!   display's full refresh rate. Input still repaints it immediately.

use std::time::Duration;

/// Slowest the app window repaints on its own while the HDR window plays:
/// 10 frames a second keeps a position readout moving without competing with
/// mpv's window for the GPU.
pub const HDR_WINDOW_FRAME: Duration = Duration::from_millis(100);

/// `true` when a frame of this window can be seen and drawn.
///
/// `minimized` is winit's `Window::is_minimized` (`None` where the platform
/// cannot tell, e.g. Wayland, which throttles hidden windows itself through
/// frame callbacks); `occluded` is the last `WindowEvent::Occluded`.
#[must_use]
pub fn should_paint(size: [u32; 2], minimized: Option<bool>, occluded: bool) -> bool {
    let [width, height] = size;
    width > 0 && height > 0 && minimized != Some(true) && !occluded
}

/// The repaint delay the host acts on for an egui request of `requested`.
#[must_use]
pub fn repaint_delay(requested: Duration, hdr_window_open: bool) -> Duration {
    if hdr_window_open {
        requested.max(HDR_WINDOW_FRAME)
    } else {
        requested
    }
}

#[cfg(test)]
mod tests {
    use super::{repaint_delay, should_paint, HDR_WINDOW_FRAME};
    use std::time::Duration;

    #[test]
    fn a_visible_window_paints() {
        assert!(should_paint([1280, 800], Some(false), false));
        assert!(should_paint([1280, 800], None, false));
    }

    #[test]
    fn a_minimised_zero_size_or_occluded_window_does_not() {
        assert!(!should_paint([0, 0], Some(false), false));
        assert!(!should_paint([1280, 0], None, false));
        assert!(!should_paint([0, 800], None, false));
        assert!(!should_paint([1280, 800], Some(true), false));
        assert!(!should_paint([1280, 800], None, true));
    }

    #[test]
    fn the_hdr_window_throttles_only_faster_requests() {
        assert_eq!(repaint_delay(Duration::ZERO, true), HDR_WINDOW_FRAME);
        assert_eq!(
            repaint_delay(Duration::from_secs(1), true),
            Duration::from_secs(1)
        );
        assert_eq!(repaint_delay(Duration::ZERO, false), Duration::ZERO);
        assert_eq!(repaint_delay(Duration::MAX, true), Duration::MAX);
    }
}
