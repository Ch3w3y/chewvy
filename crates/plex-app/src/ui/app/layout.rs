//! How the shell is laid out this frame: which layout the run uses and where
//! it came from, the zoom the window is drawn at, and the page's gutters.
//!
//! Everything here but the start-up flag is a pure function of its inputs,
//! so the precedence rules and the gutter arithmetic are tested without a
//! window. [`super::Ui::draw`] calls these at the top of every frame, before
//! any screen draws, and records the answer with
//! [`crate::ui::theme::layout::set_density`] so screens read one value.
//!
//! How the zooms combine: egui draws at `native scale x zoom factor` pixels
//! per point. The system's scale is the native part and is never overridden.
//! The zoom factor is the stored Interface size (Ctrl + plus, Ctrl + minus
//! and Ctrl + 0 step that same setting, so the keys and the Settings row
//! cannot disagree), times, in the TV layout,
//! [`crate::ui::theme::layout::ten_foot_zoom`], which makes the screen 720
//! points tall whatever its pixels and system scale. So 125% on a laptop at
//! 150% draws at 1.875 pixels per point, and 100% on a 4K television draws
//! the same 1280x720-point layout at 1x and at 2x.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Rect, Vec2};

use crate::ui::settings::{InterfaceSize, Layout};
use crate::ui::theme::{self, layout as tokens, layout::Density};

/// The environment variable that picks the layout for one run:
/// `CHEWVY_LAYOUT=tv` or `CHEWVY_LAYOUT=desktop`.
pub(crate) const ENV: &str = "CHEWVY_LAYOUT";

/// The gap between the TV layout's icon strip and the page: the strip already
/// sits inside the safe area, so only a gap is needed, not a desk gutter.
pub(crate) const TV_GAP: f32 = 24.0;

/// Set by `--tv` before the window opens.
static TV_FLAG: AtomicBool = AtomicBool::new(false);

/// Start this run in the TV layout, as `--tv` asks. Not stored: the next run
/// without the flag starts on the stored choice again.
pub fn request_tv_layout() {
    TV_FLAG.store(true, Ordering::Relaxed);
}

/// The layout the command line asked for, if any.
pub(crate) fn flag() -> Option<Layout> {
    TV_FLAG.load(Ordering::Relaxed).then_some(Layout::Tv)
}

/// Where the run's layout came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// `--tv`.
    Flag,
    /// [`ENV`].
    Env,
    /// The settings file, or its default.
    Stored,
}

/// The layout a run starts in: the command line over the environment over
/// the stored choice. A value of [`ENV`] that names no layout is ignored,
/// so a typo cannot hide the stored choice.
pub(crate) fn resolve(flag: Option<Layout>, env: Option<&str>, stored: Layout) -> (Layout, Source) {
    if let Some(layout) = flag {
        return (layout, Source::Flag);
    }
    if let Some(layout) = env.and_then(Layout::from_key) {
        return (layout, Source::Env);
    }
    (stored, Source::Stored)
}

/// The density screens are drawn at for a layout.
pub(crate) fn density(layout: Layout) -> Density {
    match layout {
        Layout::Desktop => Density::Desktop,
        Layout::Tv => Density::TenFoot,
    }
}

/// The zoom factor for this frame: the interface size, and in the ten-foot
/// density the zoom that makes a window `physical_height` pixels tall at
/// `native_scale` 720 points tall, on top of it.
pub(crate) fn zoom(
    size: InterfaceSize,
    density: Density,
    physical_height: f32,
    native_scale: f32,
) -> f32 {
    let distance = match density {
        Density::Desktop => 1.0,
        Density::TenFoot => tokens::ten_foot_zoom(physical_height, native_scale),
    };
    size.zoom() * distance
}

/// The page's left and right gutters in a panel `width` points wide whose
/// smallest gutters are `least`: those, plus an equal share each of whatever
/// would take the content column past [`tokens::CONTENT_MAX`]. With equal
/// least gutters this is [`tokens::gutters`].
pub(crate) fn capped(width: f32, least: [f32; 2]) -> [f32; 2] {
    let [left, right] = least;
    if !width.is_finite() {
        return least;
    }
    let extra = ((width - left - right - tokens::CONTENT_MAX) / 2.0).max(0.0);
    [left + extra, right + extra]
}

/// The smallest gutters a page keeps at `density`: the desk gutter on both
/// sides, or in the ten-foot density a gap from the rail strip and the safe
/// area's own margin (`safe_right`) at the right edge.
pub(crate) fn least_gutters(density: Density, safe_right: f32) -> [f32; 2] {
    match density {
        Density::Desktop => [theme::PAGE_GUTTER, theme::PAGE_GUTTER],
        Density::TenFoot => [TV_GAP, safe_right.max(0.0)],
    }
}

/// The page's content rect inside the central `panel`: in from both sides by
/// the gutters and down from the top by `top`. The bottom is the panel's, so
/// a page scrolls to the window's lower edge.
pub(crate) fn page_rect(panel: Rect, gutters: [f32; 2], top: f32) -> Rect {
    let [left, right] = gutters;
    let min_x = (panel.min.x + left).min(panel.max.x);
    let max_x = (panel.max.x - right).max(min_x);
    let min_y = (panel.min.y + top).min(panel.max.y);
    Rect::from_min_max(egui::pos2(min_x, min_y), egui::pos2(max_x, panel.max.y))
}

/// Whether a screen looks like a television that is drawn at desk size: the
/// window is full screen on a monitor at least 3840 pixels wide whose system
/// scale is 1. That is the setup (an HTPC at 96 dpi on a 4K set) where the
/// desk layout's text is a third of the size it needs; a 4K desk monitor is
/// almost always scaled, and is not asked.
pub(crate) fn looks_like_a_tv(
    fullscreen: bool,
    monitor_points: Option<Vec2>,
    pixels_per_point: f32,
    native_scale: Option<f32>,
) -> bool {
    let (Some(monitor), Some(native)) = (monitor_points, native_scale) else {
        return false;
    };
    let physical_width = monitor.x * pixels_per_point;
    fullscreen && (native - 1.0).abs() < 0.01 && physical_width >= 3839.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_flag_wins_over_the_environment_which_wins_over_the_stored_choice() {
        let tv = Some(Layout::Tv);
        assert_eq!(
            resolve(tv, Some("desktop"), Layout::Desktop),
            (Layout::Tv, Source::Flag)
        );
        assert_eq!(
            resolve(None, Some("desktop"), Layout::Tv),
            (Layout::Desktop, Source::Env)
        );
        assert_eq!(
            resolve(None, Some(" TV "), Layout::Desktop),
            (Layout::Tv, Source::Env)
        );
        assert_eq!(
            resolve(None, None, Layout::Tv),
            (Layout::Tv, Source::Stored)
        );
        // A value that names nothing leaves the stored choice in charge.
        assert_eq!(
            resolve(None, Some("couch"), Layout::Tv),
            (Layout::Tv, Source::Stored)
        );
        assert_eq!(
            resolve(None, Some(""), Layout::Desktop),
            (Layout::Desktop, Source::Stored)
        );
    }

    #[test]
    fn each_layout_has_its_density() {
        assert_eq!(density(Layout::Desktop), Density::Desktop);
        assert_eq!(density(Layout::Tv), Density::TenFoot);
    }

    #[test]
    fn the_interface_size_multiplies_the_ten_foot_zoom() {
        let normal = InterfaceSize::NORMAL;
        let large = InterfaceSize::nearest(125);
        // The desk layout is only the interface size.
        assert_eq!(zoom(normal, Density::Desktop, 2160.0, 1.0), 1.0);
        assert_eq!(zoom(large, Density::Desktop, 2160.0, 1.0), 1.25);
        // A 4K television at 1x: three times, and the size on top.
        assert_eq!(zoom(normal, Density::TenFoot, 2160.0, 1.0), 3.0);
        assert_eq!(zoom(large, Density::TenFoot, 2160.0, 1.0), 3.75);
        // The same set scaled by the system: the same layout in points.
        assert_eq!(zoom(normal, Density::TenFoot, 2160.0, 2.0), 1.5);
        // A small window in the TV layout is never drawn smaller than desk.
        assert_eq!(zoom(normal, Density::TenFoot, 600.0, 1.0), 1.0);
    }

    #[test]
    fn desk_gutters_are_the_layout_tokens() {
        for width in [712.0, 1032.0, 2496.0, 3192.0, 4872.0] {
            assert_eq!(
                capped(width, least_gutters(Density::Desktop, 0.0)),
                tokens::gutters(width, theme::PAGE_GUTTER),
                "{width}"
            );
        }
    }

    #[test]
    fn the_content_column_stops_at_its_cap_and_stays_centred() {
        // A 32:9 window less the rail.
        let [left, right] = capped(5120.0 - 248.0, [48.0, 48.0]);
        assert_eq!(left, right);
        assert_eq!(5120.0 - 248.0 - left - right, tokens::CONTENT_MAX);
        // Unequal least gutters keep their difference as the cap grows them.
        let [left, right] = capped(3000.0, [24.0, 64.0]);
        assert_eq!(right - left, 40.0);
        assert_eq!(3000.0 - left - right, tokens::CONTENT_MAX);
        // Narrow and broken widths keep the least gutters.
        assert_eq!(capped(900.0, [24.0, 64.0]), [24.0, 64.0]);
        assert_eq!(capped(f32::NAN, [48.0, 48.0]), [48.0, 48.0]);
        // Gutters wider than i8 can hold, which the panel margin once was.
        assert!(capped(5120.0, [48.0, 48.0])[0] > 127.0);
    }

    #[test]
    fn ten_foot_gutters_leave_the_safe_margin_at_the_right_edge() {
        assert_eq!(least_gutters(Density::TenFoot, 64.0), [TV_GAP, 64.0]);
        assert_eq!(least_gutters(Density::TenFoot, -3.0), [TV_GAP, 0.0]);
    }

    #[test]
    fn the_page_rect_is_the_panel_less_its_gutters_and_top() {
        let panel = Rect::from_min_max(pos2(248.0, 0.0), pos2(1280.0, 800.0));
        let page = page_rect(panel, [48.0, 48.0], 64.0);
        assert_eq!(page.min, pos2(296.0, 64.0));
        assert_eq!(page.max, pos2(1232.0, 800.0));
        // Gutters wider than the panel cannot turn the rect inside out.
        let squeezed = page_rect(panel, [900.0, 900.0], 2000.0);
        assert!(squeezed.width() >= 0.0 && squeezed.height() >= 0.0);
    }

    #[test]
    fn only_an_unscaled_full_screen_4k_display_looks_like_a_television() {
        let uhd = Some(vec2(3840.0, 2160.0));
        assert!(looks_like_a_tv(true, uhd, 1.0, Some(1.0)));
        // Points are physical over the pixels per point egui reported.
        assert!(looks_like_a_tv(
            true,
            Some(vec2(1920.0, 1080.0)),
            2.0,
            Some(1.0)
        ));
        assert!(!looks_like_a_tv(false, uhd, 1.0, Some(1.0)));
        assert!(!looks_like_a_tv(true, uhd, 1.0, Some(2.0)));
        assert!(!looks_like_a_tv(
            true,
            Some(vec2(2560.0, 1440.0)),
            1.0,
            Some(1.0)
        ));
        assert!(!looks_like_a_tv(true, None, 1.0, Some(1.0)));
        assert!(!looks_like_a_tv(true, uhd, 1.0, None));
    }
}
