//! The options an mpv core is opened with, and the two Settings choices that
//! shape them: how video is decoded and how much GPU work goes into drawing it.
//!
//! Kept apart from the player itself so the list is plain data a test can read:
//! every value here must be one mpv 0.37 (libmpv 2.2) and later accepts, since
//! a rejected option fails the whole item before it opens.

use serde::{Deserialize, Serialize};

use super::hdr::Output;
use super::prefs::Sticky;

/// The operating system an option list is built for. A parameter rather than
/// `cfg!` at each use, so the Windows list is tested on every platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// macOS.
    MacOs,
    /// Anything else.
    Other,
}

impl Platform {
    /// The platform this build runs on.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "linux") {
        Self::Linux
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Other
    };
}

/// Where video is decoded (mpv `hwdec`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decoding {
    /// The graphics card where it works, software where it does not.
    #[default]
    Auto,
    /// The graphics card, with every frame copied back to system memory.
    CopyBack,
    /// The processor only.
    Software,
}

impl Decoding {
    /// Every choice, in the order Settings draws them.
    pub const ALL: [Self; 3] = [Self::Auto, Self::CopyBack, Self::Software];

    /// What Settings shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::CopyBack => "Hardware copy-back",
            Self::Software => "Software",
        }
    }

    /// The trade-off, in a sentence or two, under the choice.
    #[must_use]
    pub fn note(self) -> &'static str {
        match self {
            Self::Auto => {
                "Decodes on the graphics card and hands frames straight to the picture \
                 where the driver allows it, copying them back where it does not. Anything \
                 the card cannot decode plays in software."
            }
            Self::CopyBack => {
                "Decodes on the graphics card but always copies each frame back through \
                 system memory: a little more CPU and memory traffic than Auto, and it avoids \
                 driver sharing problems. Try it if Auto shows a black or broken picture."
            }
            Self::Software => {
                "Decodes on the processor: the least graphics memory, more CPU and power. \
                 FFmpeg and dav1d use the CPU's vector instructions (SSE4, AVX2, AVX-512) by \
                 themselves, and nothing is lost: every codec, HDR and Dolby Vision still \
                 play. Very high bitrate 4K can stutter on an older CPU."
            }
        }
    }

    /// The `hwdec` value, the same on every platform. The `-safe` cascades
    /// only try decoders mpv knows to work and fall back to software on their
    /// own; `auto-copy-safe` has been in mpv since 0.37, so every libmpv this
    /// app accepts knows it.
    ///
    /// `auto-safe` already keeps the copy-back decoders after the zero-copy
    /// ones, so Auto stays on the graphics card on every Windows vendor
    /// without naming them (read in mpv v0.42.0, the bundled build, and
    /// v0.37.0, the oldest accepted; docs/HARDWARE_DECODE.md section g):
    /// mpv sorts every direct decoder before every `-copy` one
    /// (`video/decode/vd_lavc.c:305-307`), `auto-safe` filters by the
    /// whitelist only and not by copying (`:519-524`, `:567`), and a direct
    /// decoder whose interop the GL context lacks fails to get a device and is
    /// skipped (`:463-500`, `:587-592`). Under the window's WGL context that
    /// leaves NVIDIA on zero-copy `nvdec` (CUDA-GL) and AMD and Intel on
    /// `d3d11va-copy` (whitelisted, `:282`); under ANGLE `d3d11va` itself
    /// works. A hand-written list such as `nvdec,d3d11va-copy` would only
    /// lose that ANGLE path and the decoders mpv adds later.
    #[must_use]
    pub fn hwdec(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::CopyBack => "auto-copy-safe",
            Self::Software => "no",
        }
    }
}

/// How much GPU work and memory scaling the picture may take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoQuality {
    /// Bilinear scaling and 8-bit intermediates, for weak or shared GPUs.
    Low,
    /// Sharp scalers without the high-precision extra passes.
    #[default]
    Balanced,
    /// mpv's own `high-quality` profile.
    High,
}

impl VideoQuality {
    /// Every choice, in the order Settings draws them.
    pub const ALL: [Self; 3] = [Self::Low, Self::Balanced, Self::High];

    /// What Settings shows.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Balanced => "Balanced",
            Self::High => "High",
        }
    }

    /// The trade-off, in a sentence, under the choice.
    #[must_use]
    pub fn note(self) -> &'static str {
        match self {
            Self::Low => {
                "Simple scaling and 8-bit working images: the least graphics memory and \
                 power, for older or integrated graphics. Gradients can show bands."
            }
            Self::Balanced => {
                "Sharp scaling without the extra high-precision passes: a clean picture for \
                 a fraction of High's graphics memory."
            }
            Self::High => {
                "mpv's high-quality profile (EWA Lanczos scaling, debanding, linear-light \
                 passes): the finest picture, at the cost of up to a few hundred MiB more \
                 graphics memory at 4K."
            }
        }
    }

    /// The options this level stands for, given where the picture goes.
    ///
    /// Recent mpv defaults already scale in linear light with a sigmoid curve,
    /// which needs extra 16-bit float textures the size of the screen; Balanced
    /// and Low name every such option rather than lean on defaults that move
    /// between mpv releases.
    #[must_use]
    pub fn options(self, output: Output) -> Vec<(&'static str, &'static str)> {
        match self {
            // The profile ships with mpv, so it tracks what mpv itself calls
            // its best output; this was the app's only setting before.
            Self::High => vec![("profile", "high-quality")],
            Self::Balanced => vec![
                ("scale", "spline36"),
                ("cscale", "spline36"),
                ("dscale", "mitchell"),
                ("correct-downscaling", "yes"),
                ("linear-downscaling", "no"),
                ("sigmoid-upscaling", "no"),
                ("deband", "no"),
            ],
            Self::Low => {
                // The same choices as mpv's own `fast` profile, named here so
                // the HDR window keeps its peak detection, plus bilinear chroma.
                let mut low = vec![
                    ("scale", "bilinear"),
                    ("cscale", "bilinear"),
                    ("dscale", "bilinear"),
                    ("dither", "no"),
                    ("correct-downscaling", "no"),
                    ("linear-downscaling", "no"),
                    ("sigmoid-upscaling", "no"),
                    ("deband", "no"),
                ];
                // 8-bit intermediates halve what Smooth motion's queued frames
                // take. `rgba8` is one of the formats vo=gpu probes itself, and
                // a format it cannot use is a warning, not an error. The HDR
                // window is left on its own choice: tone-mapping through 8 bits
                // would band exactly the pictures that window is for.
                if !output.is_hdr_window() {
                    low.push(("fbo-format", "rgba8"));
                }
                low
            }
        }
    }
}

/// The two Settings choices that shape how an item is decoded and drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Video {
    /// Where frames are decoded.
    pub decoding: Decoding,
    /// How much GPU work goes into scaling them.
    pub quality: VideoQuality,
}

/// Everything set before `mpv_initialize` for one item, in the order it is
/// set: later entries override earlier ones, so the profile comes first and
/// the HDR window's and the person's carried-over choices come last.
#[must_use]
pub fn list<'a>(
    video: Video,
    output: Output,
    sticky: Sticky,
    title: &'a str,
    start: Option<&'a str>,
) -> Vec<(&'a str, &'a str)> {
    let mut options: Vec<(&str, &str)> = video.quality.options(output);
    options.extend([
        ("hwdec", video.decoding.hwdec()),
        ("keep-open", "yes"),
        ("idle", "yes"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("ytdl", "no"),
        ("cache", "yes"),
        // Read-ahead held in RAM: ~17 s of an 80 Mbps 4K remux, plenty
        // over a LAN; the seek-back cache is kept small for the same reason.
        ("demuxer-max-bytes", "128MiB"),
        ("demuxer-max-back-bytes", "32MiB"),
        ("demuxer-readahead-secs", "30"),
        ("volume-max", "150"),
        ("tone-mapping", "auto"),
        ("hdr-compute-peak", "auto"),
        ("sub-auto", "fuzzy"),
        ("sub-font-size", "44"),
        ("sub-border-size", "2.5"),
        ("sub-shadow-offset", "1"),
        ("audio-client-name", "Chewvy"),
        // With no sound device mpv would drop the audio track, which is
        // also what it does to audio it cannot decode; this keeps the two
        // apart and lets the picture play either way.
        ("audio-fallback-to-null", "yes"),
        ("title", title),
    ]);
    // The HDR window's choices override the embedded defaults above.
    options.extend(output.options());
    if let Some(secs) = start {
        options.push(("start", secs));
    }
    options.extend(sticky.properties());
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(options: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
        options
            .iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    }

    #[test]
    fn each_decoding_choice_names_its_hwdec_mode() {
        let hwdec = |decoding| {
            let video = Video {
                decoding,
                ..Video::default()
            };
            let options = list(video, Output::Embedded, Sticky::default(), "t", None);
            value(&options, "hwdec").map(str::to_owned)
        };
        assert_eq!(hwdec(Decoding::Auto).as_deref(), Some("auto-safe"));
        assert_eq!(hwdec(Decoding::CopyBack).as_deref(), Some("auto-copy-safe"));
        assert_eq!(hwdec(Decoding::Software).as_deref(), Some("no"));
        assert_eq!(Decoding::default(), Decoding::Auto);
    }

    #[test]
    fn only_high_uses_the_high_quality_profile() {
        assert_eq!(VideoQuality::default(), VideoQuality::Balanced);
        for quality in VideoQuality::ALL {
            let options = quality.options(Output::Embedded);
            let profiled = options.contains(&("profile", "high-quality"));
            assert_eq!(profiled, quality == VideoQuality::High, "{quality:?}");
        }
    }

    #[test]
    fn balanced_and_low_switch_off_the_float_texture_passes() {
        for quality in [VideoQuality::Balanced, VideoQuality::Low] {
            let options = quality.options(Output::Embedded);
            assert_eq!(value(&options, "sigmoid-upscaling"), Some("no"));
            assert_eq!(value(&options, "linear-downscaling"), Some("no"));
            assert_eq!(value(&options, "deband"), Some("no"));
        }
        let balanced = VideoQuality::Balanced.options(Output::Embedded);
        assert_eq!(value(&balanced, "scale"), Some("spline36"));
        let low = VideoQuality::Low.options(Output::Embedded);
        assert_eq!(value(&low, "scale"), Some("bilinear"));
        assert_eq!(value(&low, "fbo-format"), Some("rgba8"));
    }

    #[test]
    fn the_hdr_window_keeps_its_own_precision_and_tone_mapping() {
        let hdr = Output::HdrWindow { fullscreen: true };
        let low = VideoQuality::Low.options(hdr);
        assert_eq!(value(&low, "fbo-format"), None);
        let video = Video {
            quality: VideoQuality::Low,
            ..Video::default()
        };
        let options = list(video, hdr, Sticky::default(), "t", None);
        assert_eq!(value(&options, "vo"), Some("gpu-next"));
        assert_eq!(value(&options, "tone-mapping"), Some("auto"));
        assert_eq!(value(&options, "hdr-compute-peak"), Some("auto"));
    }

    #[test]
    fn the_profile_comes_first_and_carried_over_choices_last() {
        let video = Video {
            quality: VideoQuality::High,
            ..Video::default()
        };
        let sticky = Sticky {
            smooth: true,
            ..Sticky::default()
        };
        let options = list(video, Output::Embedded, sticky, "Title", Some("12.500"));
        assert_eq!(options.first(), Some(&("profile", "high-quality")));
        assert_eq!(options.last(), sticky.properties().last());
        assert_eq!(value(&options, "start"), Some("12.500"));
        assert_eq!(value(&options, "title"), Some("Title"));
        assert_eq!(value(&options, "vo"), Some("libmpv"));
    }
}
