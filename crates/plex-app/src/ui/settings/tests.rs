//! The settings file: what the app starts on, that a written file reads back,
//! and the mode it is written with.

use std::path::PathBuf;

/// The POSIX mode bits are what "private" means here; other hosts have no mode
/// bits to assert, so these checks stay Unix like the modes themselves.
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::player::options::{Decoding, VideoQuality};
use crate::theme_art::ThemeId;

/// A config dir of its own for one test, removed when the test ends.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("plex-settings-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("settings test io: {e}"));
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_app_starts_with_progress_sync_off_and_medium_posters() {
    let settings = Settings::default();
    assert!(!settings.progress_sync);
    assert_eq!(settings.decoding, Decoding::Auto);
    assert_eq!(settings.video_quality, VideoQuality::Balanced);
    assert_eq!(settings.poster_size, PosterSize::Medium);
    assert_eq!(
        PosterSize::ALL,
        [PosterSize::Small, PosterSize::Medium, PosterSize::Large]
    );
    assert_eq!(PosterSize::Small.label(), "Small");
}

#[test]
fn a_written_settings_file_reads_back_with_its_modes() {
    let dir = Dir::new("round-trip");
    let wanted = Settings {
        progress_sync: true,
        decoding: Decoding::CopyBack,
        video_quality: VideoQuality::High,
        poster_size: PosterSize::Large,
        hdr_auto: true,
        hdr_fullscreen: false,
        hdr_explained: true,
        check_updates: true,
        background: Background::Theme(ThemeId::Festival(crate::theme_art::Festival::Christmas)),
        library_art: false,
        interface_size: InterfaceSize::nearest(125),
        layout: Layout::Tv,
        tv_offered: true,
    };
    save_to(&dir.0, wanted).unwrap_or_else(|e| panic!("settings test io: {e}"));
    #[cfg(unix)]
    {
        let path = dir.0.join(FILE);
        assert_eq!(
            std::fs::metadata(&path)
                .unwrap_or_else(|e| panic!("settings test io: {e}"))
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "{path:?} is readable by others"
        );
    }
    assert_eq!(load_from(&dir.0), wanted);
}

#[test]
fn a_second_write_replaces_what_the_first_wrote() {
    let dir = Dir::new("rewrite");
    save_to(&dir.0, Settings::default()).unwrap_or_else(|e| panic!("settings test io: {e}"));
    save_to(
        &dir.0,
        Settings {
            poster_size: PosterSize::Small,
            ..Settings::default()
        },
    )
    .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert_eq!(load_from(&dir.0).poster_size, PosterSize::Small);
    let text = std::fs::read_to_string(dir.0.join(FILE))
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert_eq!(text.matches("poster_size").count(), 1, "{text}");
}

#[test]
fn a_file_naming_only_one_field_leaves_the_others_at_their_defaults() {
    let dir = Dir::new("partial");
    std::fs::write(dir.0.join(FILE), r#"{"poster_size":"small"}"#)
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
    let settings = load_from(&dir.0);
    assert_eq!(settings.poster_size, PosterSize::Small);
    assert!(!settings.progress_sync);
    assert_eq!(settings.decoding, Decoding::Auto);
    assert_eq!(settings.video_quality, VideoQuality::Balanced);
}

/// A file from before the three-way choice keeps what its switch said.
#[test]
fn an_older_hardware_decoding_switch_becomes_the_matching_choice() {
    let dir = Dir::new("migrate");
    for (json, wanted) in [
        (r#"{"hardware_decoding":false}"#, Decoding::Software),
        (r#"{"hardware_decoding":true}"#, Decoding::Auto),
        // The newer field wins over the older one it replaced.
        (
            r#"{"hardware_decoding":true,"decoding":"copy_back"}"#,
            Decoding::CopyBack,
        ),
    ] {
        std::fs::write(dir.0.join(FILE), json).unwrap_or_else(|e| panic!("settings test io: {e}"));
        assert_eq!(load_from(&dir.0).decoding, wanted, "{json}");
    }
}

/// A file this version writes still reads sensibly in an older one, which
/// knows only the switch.
#[test]
fn the_older_switch_is_still_written_beside_the_choice() {
    let dir = Dir::new("downgrade");
    for (decoding, hardware) in [
        (Decoding::Auto, true),
        (Decoding::CopyBack, true),
        (Decoding::Software, false),
    ] {
        save_to(
            &dir.0,
            Settings {
                decoding,
                ..Settings::default()
            },
        )
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
        let text = std::fs::read_to_string(dir.0.join(FILE))
            .unwrap_or_else(|e| panic!("settings test io: {e}"));
        let json: serde_json::Value =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("settings test json: {e}"));
        let written = json
            .get("hardware_decoding")
            .and_then(serde_json::Value::as_bool);
        assert_eq!(written, Some(hardware), "{text}");
        assert_eq!(load_from(&dir.0).decoding, decoding);
    }
}

#[test]
fn the_background_starts_automatic_with_library_art_on() {
    let settings = Settings::default();
    assert_eq!(settings.background, Background::Automatic);
    assert!(settings.library_art);
}

#[test]
fn a_chosen_theme_survives_a_restart_and_an_unknown_one_reads_as_automatic() {
    let dir = Dir::new("background");
    let western = Background::Theme(ThemeId::Genre(crate::theme_art::Genre::Western));
    save_to(
        &dir.0,
        Settings {
            background: western,
            ..Settings::default()
        },
    )
    .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert_eq!(load_from(&dir.0).background, western);
    let text = std::fs::read_to_string(dir.0.join(FILE))
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert!(text.contains(r#""background": "western""#), "{text}");

    std::fs::write(dir.0.join(FILE), r#"{"background":"violet"}"#)
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert_eq!(load_from(&dir.0).background, Background::Automatic);
}

#[test]
fn a_missing_or_unreadable_file_gives_the_defaults() {
    let dir = Dir::new("missing");
    assert_eq!(load_from(&dir.0), Settings::default());
    std::fs::write(dir.0.join(FILE), "not json")
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
    assert_eq!(load_from(&dir.0), Settings::default());
}

#[test]
fn a_settings_file_written_with_no_config_dir_creates_it_0700() {
    let parent = std::env::temp_dir().join("plex-settings-nested");
    let _ = std::fs::remove_dir_all(&parent);
    let dir = parent.join("config");
    save_to(&dir, Settings::default()).unwrap_or_else(|e| panic!("settings test io: {e}"));
    #[cfg(unix)]
    {
        assert_eq!(
            std::fs::metadata(&dir)
                .unwrap_or_else(|e| panic!("settings test io: {e}"))
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(dir.join(FILE))
                .unwrap_or_else(|e| panic!("settings test io: {e}"))
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    std::fs::remove_dir_all(&parent).unwrap_or_else(|e| panic!("settings test io: {e}"));
}

/// A file written before the interface settings existed, as 0.4.0 wrote it,
/// loads with every field it names and the new ones at their defaults.
#[test]
fn a_file_from_before_the_interface_settings_still_loads() {
    let dir = Dir::new("pre-interface");
    std::fs::write(
        dir.0.join(FILE),
        r#"{
  "progress_sync": true,
  "hardware_decoding": true,
  "decoding": "copy_back",
  "video_quality": "high",
  "poster_size": "large",
  "hdr_auto": false,
  "hdr_fullscreen": true,
  "hdr_explained": true,
  "check_updates": false,
  "background": "western",
  "library_art": false
}"#,
    )
    .unwrap_or_else(|e| panic!("settings test io: {e}"));
    let settings = load_from(&dir.0);
    assert!(settings.progress_sync);
    assert_eq!(settings.decoding, Decoding::CopyBack);
    assert_eq!(settings.poster_size, PosterSize::Large);
    assert!(!settings.check_updates);
    assert_eq!(settings.interface_size, InterfaceSize::NORMAL);
    assert_eq!(settings.layout, Layout::Desktop);
    assert!(!settings.tv_offered);
}

/// A size the screen does not offer reads as the nearest one it does, and a
/// layout a later version adds reads as Desktop, without losing the file.
#[test]
fn an_odd_interface_size_or_unknown_layout_keeps_the_rest_of_the_file() {
    let dir = Dir::new("odd-interface");
    for (json, size, layout) in [
        (r#"{"interface_size":118,"layout":"tv"}"#, 125, Layout::Tv),
        (
            r#"{"interface_size":5,"layout":"wall"}"#,
            80,
            Layout::Desktop,
        ),
        (
            r#"{"interface_size":900,"layout":"DESKTOP"}"#,
            200,
            Layout::Desktop,
        ),
    ] {
        std::fs::write(
            dir.0.join(FILE),
            format!(r#"{{"poster_size":"small",{}"#, &json[1..]),
        )
        .unwrap_or_else(|e| panic!("settings test io: {e}"));
        let settings = load_from(&dir.0);
        assert_eq!(settings.interface_size.percent(), size, "{json}");
        assert_eq!(settings.layout, layout, "{json}");
        assert_eq!(settings.poster_size, PosterSize::Small, "{json}");
    }
}

#[test]
fn the_interface_size_steps_through_the_offered_sizes() {
    let normal = InterfaceSize::NORMAL;
    assert_eq!(normal.zoom(), 1.0);
    assert_eq!(normal.label(), "100%");
    assert_eq!(normal.larger().percent(), 110);
    assert_eq!(normal.smaller().percent(), 90);
    let largest = InterfaceSize::nearest(200);
    assert_eq!(largest.larger(), largest);
    let smallest = InterfaceSize::nearest(0);
    assert_eq!(smallest.smaller(), smallest);
    // Every offered size has its own label.
    for size in InterfaceSize::ALL {
        assert_eq!(size.label(), format!("{}%", size.percent()));
    }
}

#[test]
fn a_layout_is_named_by_its_key_and_f10_swaps_it() {
    for layout in Layout::ALL {
        assert_eq!(Layout::from_key(layout.key()), Some(layout));
        assert_eq!(layout.toggled().toggled(), layout);
    }
    assert_eq!(Layout::from_key("Television"), Some(Layout::Tv));
    assert_eq!(Layout::from_key("sofa"), None);
    assert_eq!(Layout::Desktop.toggled(), Layout::Tv);
}
