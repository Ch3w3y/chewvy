//! Which of the window system's GL configurations the app window uses.
//!
//! glutin lists every configuration matching the window host's template, in
//! the window system's own order, and the upstream example took the first. On
//! a hybrid-graphics laptop that order can put Windows' GDI "generic" (GL 1.1,
//! software) formats or the integrated GPU's formats ahead of the discrete
//! GPU's, and the first one is not necessarily one Chewvy can run on. The
//! template therefore asks for no particular acceleration (so a machine with
//! only a software format still gets one) and this module ranks what comes
//! back: hardware-accelerated first, then the cheapest buffers.

use glutin::config::{Config, GlConfig as _};

/// What the ranking looks at in one configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigTraits {
    /// The window system says a GPU driver renders this format (WGL:
    /// `WGL_ACCELERATION_ARB` is not `NO_ACCELERATION`; EGL/GLX: not a
    /// "slow"/caveat config).
    pub hardware_accelerated: bool,
    /// Floating-point colour buffers: never wanted for the window surface.
    pub float_pixels: bool,
    /// Multisample count; egui and mpv draw their own anti-aliasing, so each
    /// sample is VRAM and bandwidth spent for nothing.
    pub num_samples: u8,
    /// Depth bits; the app draws no 3-D geometry.
    pub depth_size: u8,
    /// Stencil bits; nothing here uses a stencil.
    pub stencil_size: u8,
}

impl ConfigTraits {
    /// The traits glutin reports for `config`.
    #[must_use]
    pub fn of(config: &Config) -> Self {
        Self {
            hardware_accelerated: config.hardware_accelerated(),
            float_pixels: config.float_pixels(),
            num_samples: config.num_samples(),
            depth_size: config.depth_size(),
            stencil_size: config.stencil_size(),
        }
    }

    /// Sort key, lower is better. Ties keep the window system's own order.
    fn rank(&self) -> (bool, bool, u8, u16) {
        (
            !self.hardware_accelerated,
            self.float_pixels,
            self.num_samples,
            u16::from(self.depth_size).saturating_add(u16::from(self.stencil_size)),
        )
    }
}

/// Index of the best configuration in `traits`, `None` when it is empty.
///
/// Equal ranks resolve to the earliest entry, so the window system's own
/// preference still decides between configurations this ranking cannot tell
/// apart (e.g. the colour layout).
#[must_use]
pub fn best_index(traits: &[ConfigTraits]) -> Option<usize> {
    traits
        .iter()
        .enumerate()
        .min_by_key(|(index, traits)| (traits.rank(), *index))
        .map(|(index, _)| index)
}

/// The configuration the window host uses out of everything glutin offered,
/// `None` when it offered nothing.
///
/// Logs what was chosen, and warns when only unaccelerated formats existed:
/// that is the machine on which the version gate in [`super::support`] will
/// most likely refuse the context, and the log then says why.
pub fn pick_config(configs: impl Iterator<Item = Config>) -> Option<Config> {
    let configs: Vec<Config> = configs.collect();
    let traits: Vec<ConfigTraits> = configs.iter().map(ConfigTraits::of).collect();
    let index = best_index(&traits)?;
    let accelerated = traits.iter().filter(|t| t.hardware_accelerated).count();
    let chosen = traits.get(index).copied();
    log::info!(
        "window host: {} GL config(s) offered, {accelerated} hardware-accelerated; using #{index} {chosen:?}",
        configs.len(),
    );
    if accelerated == 0 {
        log::warn!(
            "window host: no hardware-accelerated GL configuration was offered; the graphics \
             driver may be missing or the window is on a software renderer"
        );
    }
    configs.into_iter().nth(index)
}

#[cfg(test)]
mod tests {
    use super::{best_index, ConfigTraits};

    fn traits(hw: bool, samples: u8, depth: u8) -> ConfigTraits {
        ConfigTraits {
            hardware_accelerated: hw,
            float_pixels: false,
            num_samples: samples,
            depth_size: depth,
            stencil_size: 0,
        }
    }

    #[test]
    fn nothing_offered_picks_nothing() {
        assert_eq!(best_index(&[]), None);
    }

    #[test]
    fn a_hardware_format_wins_over_an_earlier_software_one() {
        // The hybrid/GDI case: the generic format is listed first.
        let offered = [
            traits(false, 0, 0),
            traits(true, 4, 24),
            traits(true, 0, 24),
        ];
        assert_eq!(best_index(&offered), Some(2));
    }

    #[test]
    fn a_software_only_machine_still_gets_a_config() {
        let offered = [traits(false, 4, 0), traits(false, 0, 0)];
        assert_eq!(best_index(&offered), Some(1));
    }

    #[test]
    fn float_buffers_lose_to_plain_ones() {
        let mut float = traits(true, 0, 0);
        float.float_pixels = true;
        assert_eq!(best_index(&[float, traits(true, 0, 24)]), Some(1));
    }

    #[test]
    fn ties_keep_the_window_systems_order() {
        let offered = [traits(true, 0, 0), traits(true, 0, 0)];
        assert_eq!(best_index(&offered), Some(0));
    }
}
