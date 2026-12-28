//! The Settings entry: the account and server the app is on, what the user asks
//! of playback, and how the browsing looks — each edit written straight back to
//! `<config_dir>/settings.json`.

use egui::{Frame, Margin};

use crate::player::options::{Decoding, VideoQuality};
use crate::ui::controls::{self, Button, Kind};
use crate::ui::rail::Entry;
use crate::ui::theme::layout::Class;
use crate::ui::{brand, chips, glass, settings, theme};

use super::Ui;

/// The widest the Settings and Sources columns grow: a row is one control,
/// and a row as wide as a large window is a target nobody means to hit.
pub(super) const COLUMN: f32 = 720.0;
/// A section card's corner radius.
pub(super) const SECTION_RADIUS: f32 = 12.0;

impl Ui {
    /// Draw the Settings entry.
    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        // The title scrolls with the sections, so none is cut off under it.
        egui::ScrollArea::vertical()
            .id_salt("settings-page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                column(ui, |ui| {
                    crate::ui::legible::label(ui, egui::RichText::new("Settings").heading());
                    self.sources_section(ui);
                    self.playback_section(ui);
                    self.hdr_section(ui);
                    self.interface_section(ui);
                    self.background_section(ui);
                    self.updates_section(ui);
                    about_section(ui);
                    ui.add_space(theme::GAP);
                });
            });
    }

    /// Record one Settings edit and write it back at once, so a restart keeps
    /// what the user last chose.
    pub(super) fn set_settings(&mut self, edit: impl FnOnce(&mut settings::Settings)) {
        edit(&mut self.settings);
        settings::save(self.settings);
    }

    /// What this app can play from, in one line, and the screen that manages it.
    /// The list itself belongs to Sources: one screen shows the sources, one
    /// screen changes them.
    fn sources_section(&mut self, ui: &mut egui::Ui) {
        let summary = self.sources.summary();
        section_panel(ui, "Sources", |ui| {
            ui.label(theme::secondary(summary));
            if Button::new(Kind::Secondary, "Manage sources")
                .hint("Add a server, or sign one of them out")
                .show(ui)
                .clicked()
            {
                self.go(Entry::Sources);
            }
        });
    }

    /// The HDR window: whether HDR and Dolby Vision videos move there by
    /// themselves, and whether it opens full screen. Without the first switch
    /// the player offers a button instead.
    fn hdr_section(&mut self, ui: &mut egui::Ui) {
        section_panel(ui, "HDR & Dolby Vision", |ui| {
            ui.label(theme::secondary(
                "HDR and Dolby Vision play with correct colours in a separate HDR window, \
                 which sends real HDR to your display. Turn HDR on for the display in your \
                 system settings first.",
            ));
            let auto = self.settings.hdr_auto;
            if setting_row(
                ui,
                "Open in the HDR window",
                "Move HDR and Dolby Vision videos there automatically",
                auto,
            ) {
                self.set_settings(|stored| stored.hdr_auto = !auto);
            }
            let full = self.settings.hdr_fullscreen;
            if setting_row(
                ui,
                "Start full screen",
                "Open the HDR window full screen; F toggles it either way",
                full,
            ) {
                self.set_settings(|stored| stored.hdr_fullscreen = !full);
            }
        });
    }

    /// What the user asks of playback, written to the settings file at once.
    fn playback_section(&mut self, ui: &mut egui::Ui) {
        section_panel(ui, "Playback", |ui| {
            let sync = self.settings.progress_sync;
            if setting_row(
                ui,
                "Progress sync",
                "Keep what this client has watched in step with the server",
                sync,
            ) {
                self.set_settings(|stored| stored.progress_sync = !sync);
            }
            ui.add_space(theme::SPACING_BASE);
            let decoding = self.settings.decoding;
            if let Some(chosen) = choice(
                ui,
                "Decoding",
                &Decoding::ALL,
                decoding,
                Decoding::label,
                Decoding::note,
            ) {
                self.set_settings(|stored| stored.decoding = chosen);
            }
            ui.add_space(theme::SPACING_BASE);
            let quality = self.settings.video_quality;
            if let Some(chosen) = choice(
                ui,
                "Video quality",
                &VideoQuality::ALL,
                quality,
                VideoQuality::label,
                VideoQuality::note,
            ) {
                self.set_settings(|stored| stored.video_quality = chosen);
            }
            ui.label(
                theme::secondary("Decoding and video quality apply from the next video you start.")
                    .size(theme::CAPTION_SIZE),
            );
        });
    }

    /// How large everything is drawn, the layout for a desk or a television,
    /// and how wide the library grid lays its posters out.
    fn interface_section(&mut self, ui: &mut egui::Ui) {
        section_panel(ui, "Interface", |ui| {
            let size = self.settings.interface_size;
            if let Some(chosen) = chip_row_titled(
                ui,
                "Interface size",
                &settings::InterfaceSize::ALL,
                size,
                settings::InterfaceSize::label,
            ) {
                self.set_settings(|stored| stored.interface_size = chosen);
            }
            ui.label(
                theme::secondary(
                    "Over your system's own scale. Ctrl + plus, Ctrl + minus and Ctrl + 0 \
                     change it on any screen.",
                )
                .size(theme::CAPTION_SIZE),
            );
            ui.add_space(theme::SPACING_BASE);
            let layout = self.layout;
            if let Some(chosen) = choice(
                ui,
                "Layout",
                &settings::Layout::ALL,
                layout,
                settings::Layout::label,
                settings::Layout::note,
            ) {
                self.choose_layout(ui.ctx(), chosen);
            }
            if self.layout_source != super::shell_layout::Source::Stored {
                ui.label(
                    theme::secondary(format!(
                        "This run started in the {} layout from {}.",
                        self.layout.label(),
                        match self.layout_source {
                            super::shell_layout::Source::Flag => "--tv",
                            _ => super::shell_layout::ENV,
                        }
                    ))
                    .size(theme::CAPTION_SIZE),
                );
            }
            if self.layout == settings::Layout::Tv
                && Button::new(Kind::Secondary, "Quit Chewvy")
                    .hint("Close the app; the TV layout has no window buttons")
                    .show(ui)
                    .clicked()
            {
                crate::ui::chrome::request_quit();
            }
            ui.add_space(theme::SPACING_BASE);
            ui.label(theme::secondary("Poster size"));
            let current = self.settings.poster_size;
            if let Some(size) = chip_row(
                ui,
                &settings::PosterSize::ALL,
                current,
                settings::PosterSize::label,
            ) {
                self.set_settings(|settings| settings.poster_size = size);
            }
        });
    }
}

/// One row of chips, the `current` one lit; answers the chip clicked when it
/// is not already the current one.
fn chip_row<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    all: &[T],
    current: T,
    label: fn(T) -> &'static str,
) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = chips::GAP;
        for &option in all {
            let chosen = option == current;
            let chip = chips::slot(ui, label(option));
            chips::paint(ui, &chip, label(option), chosen, false);
            if chip.response.clicked() && !chosen {
                picked = Some(option);
            }
        }
    });
    picked
}

/// [`chip_row`] under a title.
fn chip_row_titled<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: &str,
    all: &[T],
    current: T,
    label: fn(T) -> &'static str,
) -> Option<T> {
    ui.label(theme::secondary(title));
    chip_row(ui, all, current, label)
}

/// A column of [`COLUMN`] points for a page of sections, at the page's left
/// edge, or centred in it in a wide window, where a column at the left left
/// more than half the window empty beside it.
pub(super) fn column<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let room = ui.available_width();
    let width = COLUMN.min(room);
    let wide = Class::of(ui.ctx().content_rect().width()) == Class::Wide;
    let left = if wide {
        ((room - width) / 2.0).max(0.0)
    } else {
        0.0
    };
    let spacing = ui.spacing().item_spacing;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(left);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = spacing;
            ui.set_width(width);
            contents(ui)
        })
        .inner
    })
    .inner
}

/// A titled choice of a few options with the current one's trade-off written
/// under it, so what a choice costs is read before it is made.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: &str,
    all: &[T],
    current: T,
    label: fn(T) -> &'static str,
    note: fn(T) -> &'static str,
) -> Option<T> {
    ui.label(theme::secondary(title));
    let picked = chip_row(ui, all, current, label);
    ui.label(theme::secondary(note(picked.unwrap_or(current))).size(theme::CAPTION_SIZE));
    picked
}

/// What this build is, whose it is not, and the attribution its bundled
/// artwork and font are licensed under.
fn about_section(ui: &mut egui::Ui) {
    section_panel(ui, "About", |ui| {
        ui.label(concat!("Chewvy ", env!("CARGO_PKG_VERSION")));
        ui.label(theme::secondary(brand::NOT_AFFILIATED));
        ui.add_space(theme::SPACING_BASE);
        // The credits read as one block, not as paragraphs.
        ui.spacing_mut().item_spacing.y = theme::SPACING_BASE;
        for credit in brand::CREDITS {
            ui.label(theme::secondary(credit).size(theme::CAPTION_SIZE));
        }
        photo_credits(ui);
        ui.label(
            theme::secondary("Free software under the GNU General Public License.")
                .size(theme::CAPTION_SIZE),
        );
    });
}

/// Every bundled photograph's credit, as its licence asks: title, author,
/// licence, and the source page a click opens.
fn photo_credits(ui: &mut egui::Ui) {
    ui.label(
        theme::secondary(
            "Background photographs from Wikimedia Commons, cropped, resized and \
             darkened; the browsing copies are blurred:",
        )
        .size(theme::CAPTION_SIZE),
    );
    for photo in &crate::ui::backdrop::PHOTOS {
        let licence = if photo.licence_url.is_empty() {
            String::new()
        } else {
            format!("\nLicence: {}", photo.licence_url)
        };
        let line = format!("{}: {}", photo.theme.name(), photo.credit());
        let response = ui
            .add(
                egui::Label::new(theme::secondary(line).size(theme::CAPTION_SIZE))
                    .sense(egui::Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{}{licence}", photo.page));
        if response.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(photo.page));
        }
    }
}

/// One Settings section: its title and its controls on a glass card, so the
/// sections read as separate cards in the app's own material.
pub(super) fn section_panel(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    glass_card(ui, |ui| {
        ui.label(theme::strong(title.to_owned()).size(theme::H2_SIZE));
        ui.add_space(theme::SPACING_BASE);
        contents(ui);
    });
}

/// A footnote on the same glass as the sections, so small text never sits
/// straight on the photograph.
pub(super) fn note_panel(ui: &mut egui::Ui, note: &str) {
    glass_card(ui, |ui| {
        ui.label(theme::secondary(note).size(theme::CAPTION_SIZE));
    });
}

fn glass_card(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(theme::GAP);
    let slot = glass::reserve(ui.painter());
    let card = Frame::NONE
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), contents);
        });
    glass::fill(
        ui.painter(),
        slot,
        card.response.rect,
        SECTION_RADIUS,
        theme::current().glass.section,
    );
}

/// One setting as a row of its section: label and description at the left,
/// its switch at the right edge. The whole row is the control and answers
/// whether it was clicked.
pub(super) fn setting_row(ui: &mut egui::Ui, label: &str, note: &str, on: bool) -> bool {
    controls::switch_row(ui, label, Some(note), on).clicked()
}
