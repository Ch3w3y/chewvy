//! Layout tokens: how a page's measures follow the window it is drawn in.
//!
//! Colours live in [`super::tokens`]; this is the same idea for space. The
//! app is drawn in windows from a 960x560 laptop tile to a 32:9 monitor and a
//! television across the room, and one set of fixed measures suits none of
//! the ends: text lines run too long on an ultrawide, a hero fills a short
//! window, and a television cuts off or cannot show what a desk monitor
//! shows at arm's length.
//!
//! Everything here is a pure function of a size, so a screen asks "what
//! class of window is this" or "how wide may this text run" instead of
//! comparing against a number of its own, and so each answer is tested.
//!
//! Three things are described:
//!
//! - [`Class`]: the window's width class and [`Shape`], the breakpoints
//!   every screen shares.
//! - Measures that stop growing: [`reading_width`] for a block of text and
//!   [`gutters`] for a page's content column.
//! - The ten-foot (television) [`Density`]: larger type and targets through
//!   one zoom factor ([`ten_foot_zoom`]) and the [`safe_area`] an overscanning
//!   panel leaves.

use egui::{Rect, Vec2};

/// Below this window width the rail and a page compete for room: a screen
/// may drop to its narrowest arrangement.
pub const COMPACT_BELOW: f32 = 1100.0;
/// From this window width up a page has room to spare: side panels sit
/// beside their content and lists may run in columns.
pub const WIDE_FROM: f32 = 1800.0;
/// Width over height from which a window is ultrawide (21:9 is 2.33; 16:9 is
/// 1.78; this sits between them, nearer 21:9).
pub const ULTRAWIDE_ASPECT: f32 = 2.1;
/// The widest a block of running text is laid out: about 75 characters of
/// body type, the longest line the eye follows back comfortably.
pub const READING_WIDTH: f32 = 640.0;
/// The widest a page's content column grows. Past this a grid's rows are
/// longer than the eye tracks and a shelf's cards sit a head-turn from its
/// title, so the room goes to the gutters instead.
pub const CONTENT_MAX: f32 = 2400.0;
/// The smallest box a control answers the pointer in: WCAG 2.2's target size.
pub const MIN_TARGET: f32 = 24.0;
/// The smallest box a control a remote or a pad drives is drawn in, in
/// ten-foot points: what stays easy to pick out from across a room.
pub const TEN_FOOT_TARGET: f32 = 48.0;
/// The height, in points, a ten-foot layout is designed to: a 1080p
/// television is drawn at 1.5 times a desk window's size, a 4K one at 3.
pub const TEN_FOOT_HEIGHT: f32 = 720.0;
/// The share of each edge a television may cut off: the 5% "title safe"
/// margin broadcast uses, which also covers sets that overscan by default.
pub const OVERSCAN: f32 = 0.05;

/// A window's width class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// Narrower than [`COMPACT_BELOW`].
    Compact,
    /// A desk window: the measures the app was drawn for.
    Regular,
    /// [`WIDE_FROM`] and wider.
    Wide,
}

impl Class {
    /// The class of a window `width` points wide. A width that is not a
    /// number is treated as the regular case rather than an extreme.
    #[must_use]
    pub fn of(width: f32) -> Self {
        if width.is_nan() {
            Self::Regular
        } else if width < COMPACT_BELOW {
            Self::Compact
        } else if width < WIDE_FROM {
            Self::Regular
        } else {
            Self::Wide
        }
    }
}

/// A window's proportions, apart from its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Taller than wide: a rotated monitor or a narrow tile.
    Portrait,
    /// Between square and 16:9 or a little past it.
    Landscape,
    /// [`ULTRAWIDE_ASPECT`] or wider: 21:9 and 32:9.
    Ultrawide,
}

impl Shape {
    /// The shape of a window of `size`. An empty or broken size is landscape.
    #[must_use]
    pub fn of(size: Vec2) -> Self {
        if !size.x.is_finite() || !size.y.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
            return Self::Landscape;
        }
        let aspect = size.x / size.y;
        if aspect < 1.0 {
            Self::Portrait
        } else if aspect >= ULTRAWIDE_ASPECT {
            Self::Ultrawide
        } else {
            Self::Landscape
        }
    }
}

/// The width a block of text is laid out in when `available` points are
/// free: all of it down to `floor`, and no more than [`READING_WIDTH`]. The
/// floor wins over the room, as the fixed width it replaces did, so a row
/// keeps its shape in the narrowest window and scrolls instead of collapsing.
#[must_use]
pub fn reading_width(available: f32, floor: f32) -> f32 {
    let floor = floor.min(READING_WIDTH);
    if available.is_nan() {
        return floor;
    }
    available.clamp(floor, READING_WIDTH)
}

/// A page's left and right gutters in a panel `width` points wide whose
/// smallest gutter is `gutter`: equal, and growing once the content column
/// would pass [`CONTENT_MAX`], so the column stays centred in the room a
/// very wide window gives it.
#[must_use]
pub fn gutters(width: f32, gutter: f32) -> [f32; 2] {
    if !width.is_finite() {
        return [gutter, gutter];
    }
    let side = ((width - CONTENT_MAX) / 2.0).max(gutter);
    [side, side]
}

/// How the interface is sized for where its viewer sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// At a desk, with a pointer: the measures as written.
    #[default]
    Desktop,
    /// Across a room, with a remote, a pad or the arrow keys.
    TenFoot,
}

impl Density {
    /// The smallest box a control is given at this density, in points.
    #[must_use]
    pub fn min_target(self) -> f32 {
        match self {
            Self::Desktop => MIN_TARGET,
            Self::TenFoot => TEN_FOOT_TARGET,
        }
    }

    /// The share of each edge kept clear of content at this density.
    #[must_use]
    pub fn overscan(self) -> f32 {
        match self {
            Self::Desktop => 0.0,
            Self::TenFoot => OVERSCAN,
        }
    }
}

/// The density the window is drawn at this frame.
///
/// One value per window, kept in egui's memory so every screen reads the same
/// one without it being threaded through each `show` call. The app shell sets
/// it at the top of a frame ([`set_density`]) from the stored layout choice;
/// screens only read it. `Desktop` until set.
#[must_use]
pub fn density(ctx: &egui::Context) -> Density {
    ctx.data(|d| d.get_temp::<Density>(density_id()))
        .unwrap_or_default()
}

/// Record the density for this window; see [`density`].
pub fn set_density(ctx: &egui::Context, density: Density) {
    ctx.data_mut(|d| d.insert_temp(density_id(), density));
}

fn density_id() -> egui::Id {
    egui::Id::new("chewvy-layout-density")
}

/// The zoom factor (what `egui::Context::set_zoom_factor` takes) that draws
/// a ten-foot layout on a screen `physical_height` pixels tall whose own
/// scale factor is `native_scale`: the one that makes the screen
/// [`TEN_FOOT_HEIGHT`] points tall. Kept within 1 and 4, and never under 1
/// (a ten-foot layout is not smaller than the desk one).
#[must_use]
pub fn ten_foot_zoom(physical_height: f32, native_scale: f32) -> f32 {
    if !physical_height.is_finite() || !native_scale.is_finite() || native_scale <= 0.0 {
        return 1.0;
    }
    (physical_height / TEN_FOOT_HEIGHT / native_scale).clamp(1.0, 4.0)
}

/// `screen` less the `overscan` share of its width and height on every edge:
/// where text and controls may be placed. Artwork and the backdrop still run
/// to the real edges, so a set that shows the whole picture has no border.
#[must_use]
pub fn safe_area(screen: Rect, overscan: f32) -> Rect {
    let share = if overscan.is_finite() {
        overscan.clamp(0.0, 0.2)
    } else {
        0.0
    };
    screen.shrink2(Vec2::new(screen.width() * share, screen.height() * share))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn density_defaults_to_desktop_and_round_trips() {
        let ctx = egui::Context::default();
        assert_eq!(density(&ctx), Density::Desktop);
        set_density(&ctx, Density::TenFoot);
        assert_eq!(density(&ctx), Density::TenFoot);
    }

    #[test]
    fn the_width_classes_meet_at_their_breakpoints() {
        assert_eq!(Class::of(960.0), Class::Compact);
        assert_eq!(Class::of(1099.9), Class::Compact);
        assert_eq!(Class::of(1100.0), Class::Regular);
        assert_eq!(Class::of(1280.0), Class::Regular);
        assert_eq!(Class::of(1800.0), Class::Wide);
        assert_eq!(Class::of(5120.0), Class::Wide);
        assert_eq!(Class::of(f32::NAN), Class::Regular);
        assert!(Class::Compact < Class::Regular && Class::Regular < Class::Wide);
    }

    #[test]
    fn a_window_is_told_by_its_proportions() {
        assert_eq!(Shape::of(vec2(1920.0, 1080.0)), Shape::Landscape);
        assert_eq!(Shape::of(vec2(1280.0, 800.0)), Shape::Landscape);
        assert_eq!(Shape::of(vec2(3440.0, 1440.0)), Shape::Ultrawide);
        assert_eq!(Shape::of(vec2(5120.0, 1440.0)), Shape::Ultrawide);
        assert_eq!(Shape::of(vec2(1080.0, 1920.0)), Shape::Portrait);
        assert_eq!(Shape::of(vec2(0.0, 0.0)), Shape::Landscape);
        assert_eq!(Shape::of(vec2(f32::NAN, 100.0)), Shape::Landscape);
    }

    #[test]
    fn text_stops_widening_at_the_reading_width() {
        assert_eq!(reading_width(500.0, 360.0), 500.0);
        assert_eq!(reading_width(3000.0, 360.0), READING_WIDTH);
        // Narrower than the floor, the floor holds.
        assert_eq!(reading_width(200.0, 360.0), 360.0);
        assert_eq!(reading_width(f32::NAN, 360.0), 360.0);
        // A floor above the reading width cannot invert the clamp.
        assert_eq!(reading_width(900.0, 800.0), READING_WIDTH);
    }

    #[test]
    fn the_gutters_grow_only_past_the_widest_column() {
        assert_eq!(gutters(1032.0, 48.0), [48.0, 48.0]);
        assert_eq!(gutters(CONTENT_MAX + 96.0, 48.0), [48.0, 48.0]);
        // A 32:9 window's panel: the column holds at its cap, centred.
        let [left, right] = gutters(4872.0, 48.0);
        assert_eq!(left, right);
        assert_eq!(4872.0 - left - right, CONTENT_MAX);
        assert_eq!(gutters(f32::INFINITY, 48.0), [48.0, 48.0]);
    }

    #[test]
    fn ten_foot_zoom_draws_a_television_720_points_tall() {
        // 1080p at the system's 100%: one and a half times desk size.
        assert_eq!(ten_foot_zoom(1080.0, 1.0), 1.5);
        // 4K whether or not the system already scales it by two.
        assert_eq!(ten_foot_zoom(2160.0, 1.0), 3.0);
        assert_eq!(ten_foot_zoom(2160.0, 2.0), 1.5);
        // Never smaller than the desk layout, never absurd, never NaN.
        assert_eq!(ten_foot_zoom(600.0, 1.0), 1.0);
        assert_eq!(ten_foot_zoom(8640.0, 1.0), 4.0);
        assert_eq!(ten_foot_zoom(f32::NAN, 1.0), 1.0);
        assert_eq!(ten_foot_zoom(1080.0, 0.0), 1.0);
    }

    #[test]
    fn the_safe_area_keeps_five_percent_of_every_edge_clear() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let safe = safe_area(screen, Density::TenFoot.overscan());
        assert_eq!(safe.min, pos2(64.0, 36.0));
        assert_eq!(safe.max, pos2(1216.0, 684.0));
        assert_eq!(safe_area(screen, Density::Desktop.overscan()), screen);
        // A broken or absurd share cannot swallow the screen.
        assert_eq!(safe_area(screen, f32::NAN), screen);
        assert!(safe_area(screen, 0.9).width() > 0.0);
    }

    #[test]
    fn a_ten_foot_target_is_larger_than_a_pointer_one() {
        assert!(Density::TenFoot.min_target() > Density::Desktop.min_target());
        assert_eq!(Density::default(), Density::Desktop);
    }
}
