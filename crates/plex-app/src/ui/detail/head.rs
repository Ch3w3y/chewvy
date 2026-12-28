//! The detail page's head: the item's art full-bleed behind it, the title art,
//! the meta row, the summary and the play buttons on the left, and the
//! versions the item can play from in a frosted panel on the right (under
//! them in a narrow window).

use egui::text::LayoutJob;
use egui::{pos2, vec2, CornerRadius, Painter, Pos2, Rect, Sense};
use plex_core::library::{Item, Media};

use super::{
    ancestors, backdrop, episode_heading, logo, pill_text, play_target, runtime, version_badges,
    Action, Ancestor, Page, Target,
};
use crate::source::Origin;
use crate::ui::controls::{Button, Kind};
use crate::ui::marks::icon::{self, Icon, Size};
use crate::ui::overlay::{self, Heading, BUTTON};
use crate::ui::{bleed, glass, images, marks, theme};

/// The art's height under the head.
const ART_HEIGHT: f32 = 640.0;
/// The head's distance below the Back button's row.
const TOP: f32 = 28.0;
/// The text column's widest.
const COLUMN: f32 = 620.0;
/// The versions panel's width, and the window content width below which it
/// moves under the text column.
const PANEL: [f32; 2] = [400.0, 900.0];
/// The gap between the column and the panel, and after the head.
const GAP: f32 = 40.0;
/// The box a `clearLogo` is fitted into.
const LOGO_BOX: [f32; 2] = [380.0, 140.0];
/// The "Use as background" row under the buttons.
const BACKGROUND_ROW: f32 = 32.0;
/// Rows the summary may use.
const SUMMARY_ROWS: usize = 5;
/// A version row's height inside the panel.
const VERSION_ROW: f32 = 60.0;
/// The panel's inner padding.
const PAD: f32 = 18.0;
/// The strength of the wash under the selected version's row.
const ROW_FILL: u8 = 20;

/// Draw the head from the cursor and answer with a button's click.
/// `[playing, pinned]`: an item is in the player, and the background is this
/// title's backdrop.
pub fn show(
    ui: &mut egui::Ui,
    page: &Page,
    artwork: &mut images::Artwork,
    state: [bool; 2],
    servers: crate::source::Servers<'_>,
) -> Option<Action> {
    let item = &page.item;
    let window = ui.ctx().content_rect();
    let origin = ui.cursor().min;
    // The art starts at the window's top while the page is scrolled to its
    // top, and scrolls away with it.
    let scrolled = ui.clip_rect().top() - ui.min_rect().top();
    let art_rect = bleed::rect(window, window.top() - scrolled, ART_HEIGHT);
    let backdrop_art = backdrop(item);
    let texture = artwork.hero_texture(
        backdrop_art.as_deref(),
        art_rect.width() as u32,
        art_rect.height() as u32,
    );
    bleed::paint(ui.ctx(), art_rect, texture, bleed::Mask::Detail);

    let width = ui.available_width();
    let beside = width >= PANEL[1] && !item.media.is_empty();
    let column = if beside {
        (width - PANEL[0] - GAP).min(COLUMN)
    } else {
        width.min(COLUMN)
    };
    let top = origin.y + TOP;
    let (column_height, action) =
        column_block(ui, pos2(origin.x, top), column, page, artwork, state);
    let mut height = TOP + column_height;
    if !item.media.is_empty() {
        let panel_origin = if beside {
            pos2(origin.x + width - PANEL[0], top)
        } else {
            pos2(origin.x, top + column_height + GAP)
        };
        let panel_height = versions(
            ui.painter(),
            panel_origin,
            PANEL[0].min(width),
            item,
            servers.of(item),
        );
        height = height.max(panel_origin.y - origin.y + panel_height);
    }
    // The column's controls are placed at their own positions, and one of
    // them (the background link) is laid out by a child `Ui`, which moves
    // this one's cursor down past it. Only what is left of the head is
    // reserved, so the head is counted once and the section under it starts
    // one gap below, not a second head's height further down.
    let reserved = ui.cursor().min.y - origin.y;
    ui.allocate_exact_size(vec2(width, remaining(height, reserved)), Sense::hover());
    action
}

/// The height still to reserve under a head `height` tall when the layout has
/// already moved `reserved` points down it: the rest of the head and the gap
/// after it. Never negative, and a cursor that has not moved (or a broken
/// measure) reserves the whole head.
#[must_use]
pub(super) fn remaining(height: f32, reserved: f32) -> f32 {
    let reserved = if reserved.is_finite() {
        reserved.max(0.0)
    } else {
        0.0
    };
    (height + GAP - reserved).max(0.0)
}

/// The text column from `origin`: heading, episode line, meta, summary and
/// buttons. Answers its height and a click.
fn column_block(
    ui: &mut egui::Ui,
    origin: Pos2,
    width: f32,
    page: &Page,
    artwork: &mut images::Artwork,
    [playing, pinned]: [bool; 2],
) -> (f32, Option<Action>) {
    let item = &page.item;
    let painter = ui.painter().clone();
    let heading = Heading::new(
        &painter,
        item.title.as_deref().unwrap_or("(untitled)"),
        logo(item).as_deref(),
        artwork,
        LOGO_BOX,
        width,
    );
    let mut y = origin.y;
    let mut action = None;
    let above = ancestors(item);
    if !above.is_empty() {
        let (height, clicked) = ancestor_links(ui, pos2(origin.x, y), &above);
        action = clicked;
        y += height + 12.0;
    }
    let heading_height = heading.height();
    heading.paint(&painter, pos2(origin.x, y));
    y += heading_height + 16.0;
    if let Some(line) = episode_heading(item) {
        let galley = painter.layout(line, theme::semibold(16.0), theme::palette().accent, width);
        let height = galley.rect.height();
        crate::ui::legible::on_art(&painter, pos2(origin.x, y), galley);
        y += height + 12.0;
    }
    let meta = painter.layout_no_wrap(
        meta_text(item),
        theme::medium(14.0),
        theme::palette().art_meta,
    );
    y += overlay::meta_row(&painter, pos2(origin.x, y), width, meta, item) + 16.0;
    if let Some(summary) = item
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut job = LayoutJob::simple(
            summary.to_owned(),
            theme::medium(15.0),
            theme::palette().art_body,
            width,
        );
        job.wrap.max_rows = SUMMARY_ROWS;
        let galley = painter.layout_job(job);
        let height = galley.rect.height();
        crate::ui::legible::on_art(&painter, pos2(origin.x, y), galley);
        y += height + 20.0;
    }
    if let Some(target) = play_target(page) {
        action = action.or(buttons(ui, pos2(origin.x, y), page, target, playing));
    }
    if play_target(page).is_some() {
        y += BUTTON[0];
    }
    if pinnable(item) {
        y += 8.0;
        let rect = Rect::from_min_size(pos2(origin.x, y), vec2(width, BACKGROUND_ROW));
        let label = if pinned {
            "Stop using as background"
        } else {
            "Use as background"
        };
        let hint = if pinned {
            "Go back to the background theme chosen in Settings"
        } else {
            "Show this title's backdrop behind the app until you unpin it"
        };
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                Button::new(Kind::Quiet, label)
                    .over_art()
                    .hint(hint)
                    .show(ui)
                    .clicked()
            })
            .inner;
        if clicked {
            action = action.or(Some(Action::Background));
        }
        y += BACKGROUND_ROW;
    }
    (y - origin.y, action)
}

/// The pages above this one as links, `Show › Season 2`, so an episode
/// opened from Home or Search leads to its season and its show. Answers the
/// row's height and a click.
fn ancestor_links(ui: &mut egui::Ui, origin: Pos2, above: &[Ancestor]) -> (f32, Option<Action>) {
    let painter = ui.painter().clone();
    let mut x = origin.x;
    let mut height: f32 = 0.0;
    let mut clicked = None;
    for (index, ancestor) in above.iter().enumerate() {
        let galley = painter.layout_no_wrap(
            ancestor.title.clone(),
            theme::semibold(15.0),
            theme::palette().text,
        );
        if index > 0 {
            let center = pos2(
                x + 2.0 + icon::SIZE / 2.0,
                origin.y + galley.rect.height() / 2.0,
            );
            let ink = theme::palette().art_meta;
            crate::ui::legible::icon_on_art(&painter, Icon::ChevronRight, center, ink);
            x += icon::SIZE + 4.0;
        }
        let rect = Rect::from_min_size(pos2(x, origin.y), galley.rect.size());
        let link = ui
            .interact(
                rect.expand(4.0),
                ui.id().with(("ancestor", index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Go to {}", ancestor.title));
        crate::ui::legible::on_art(&painter, rect.min, galley);
        crate::ui::controls::ring_when_focused(&painter, &link, rect.expand(4.0), 6.0);
        if link.hovered() {
            painter.line_segment(
                [rect.left_bottom(), rect.right_bottom()],
                egui::Stroke::new(1.0, theme::palette().text),
            );
        }
        if link.clicked() {
            clicked = Some(Action::Open {
                rating_key: ancestor.rating_key.clone(),
                title: ancestor.title.clone(),
            });
        }
        x = rect.right();
        height = height.max(rect.height());
    }
    (height, clicked)
}

/// `2024 · Science Fiction, Adventure · 2h 47m`: what the answer names.
#[must_use]
pub fn meta_text(item: &Item) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(item.year.map(|year| year.to_string()));
    let genres: Vec<&str> = item.genres.iter().take(2).map(String::as_str).collect();
    if !genres.is_empty() {
        parts.push(genres.join(", "));
    }
    if matches!(item.kind.as_deref(), Some("movie") | Some("episode")) {
        parts.extend(runtime(item.duration));
    }
    parts.join("  ·  ")
}

/// `Resume from 1:37:12` and `Play from start`, or the single play button.
fn buttons(
    ui: &mut egui::Ui,
    origin: Pos2,
    page: &Page,
    target: Target,
    playing: bool,
) -> Option<Action> {
    let id = ui
        .id()
        .with(("detail-play", page.item.rating_key.as_deref()));
    let label = match target.start {
        Some(start) => format!("Resume from {}", clock(start)),
        None => pill_text(page).unwrap_or_else(|| "Play".to_owned()),
    };
    // One row for the arrows, and where the focus starts on the page.
    crate::ui::tenfoot::enter(ui.ctx(), "detail-buttons", crate::ui::tenfoot::Group::row());
    let action = button_row(ui, origin, id, &label, page, target, playing);
    crate::ui::tenfoot::leave(ui.ctx());
    action
}

/// The buttons of [`buttons`], left to right.
fn button_row(
    ui: &mut egui::Ui,
    origin: Pos2,
    id: egui::Id,
    label: &str,
    page: &Page,
    target: Target,
    playing: bool,
) -> Option<Action> {
    let play = overlay::primary(ui, origin, id, label, None, !playing);
    crate::ui::tenfoot::default_focus(&play);
    if !playing && play.clicked() {
        return Some(Action::Play(target));
    }
    let mut right = play.rect.max.x;
    if target.start.is_some() {
        let from_start = overlay::secondary(
            ui,
            pos2(right + 12.0, origin.y),
            id.with("start"),
            None,
            "Play from start",
            !playing,
        );
        right = from_start.rect.max.x;
        if !playing && from_start.clicked() {
            return Some(Action::Play(Target {
                start: None,
                ..target
            }));
        }
    }
    // Jellyfin servers group any title; a Plex room plays one film or
    // episode.
    let shared = match crate::source::split(&target.rating_key).0 {
        Origin::Jellyfin(_) => true,
        Origin::Plex => matches!(page.item.kind.as_deref(), Some("movie" | "episode")),
    };
    if shared {
        let together = overlay::secondary(
            ui,
            pos2(right + 12.0, origin.y),
            id.with("together"),
            None,
            "Watch together",
            !playing,
        );
        if !playing && together.clicked() {
            return Some(Action::Together {
                target,
                anchor: together.rect,
            });
        }
    }
    None
}

/// A film or a show with a backdrop can be the background; an episode's or a
/// season's art is its show's, which the show's own page pins.
fn pinnable(item: &Item) -> bool {
    matches!(item.kind.as_deref(), Some("movie" | "show")) && item.art.is_some()
}

/// `1:37:12`, or `37:12` under an hour.
#[must_use]
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The frosted "Play from" panel listing the item's versions; answers its
/// height. The first version is the one the play buttons open.
fn versions(
    painter: &Painter,
    origin: Pos2,
    width: f32,
    item: &Item,
    source: (Origin, &str),
) -> f32 {
    let count = item.media.len();
    let note = if count > 1 {
        "The ticked version plays. Choose a quality in the player to have the server convert it."
    } else {
        "Plays the file as it is. Choose a quality in the player to have the server convert it."
    };
    let note = painter.layout(
        note.to_owned(),
        theme::medium(12.5),
        theme::palette().secondary,
        width - 2.0 * PAD - 8.0,
    );
    let height = PAD + 30.0 + count as f32 * (VERSION_ROW + 6.0) + 8.0 + note.rect.height() + PAD;
    let rect = Rect::from_min_size(origin, vec2(width, height));
    glass::panel(painter, rect, 12.0, theme::current().glass.panel);

    let inner = rect.shrink(PAD);
    painter.text(
        pos2(inner.min.x + 4.0, inner.min.y + 10.0),
        egui::Align2::LEFT_CENTER,
        "Play from",
        theme::bold(15.0),
        theme::palette().text,
    );
    let found = if count == 1 {
        "1 version".to_owned()
    } else {
        format!("{count} versions")
    };
    painter.text(
        pos2(inner.max.x - 4.0, inner.min.y + 10.0),
        egui::Align2::RIGHT_CENTER,
        found,
        theme::medium(12.5),
        theme::palette().secondary,
    );
    let mut y = inner.min.y + 30.0;
    for (index, media) in item.media.iter().enumerate() {
        let row = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), VERSION_ROW));
        version_row(painter, row, media, index == 0, &source.0, source.1);
        y += VERSION_ROW + 6.0;
    }
    painter.galley(
        pos2(inner.min.x + 4.0, y + 8.0),
        note,
        theme::palette().secondary,
    );
    height
}

/// One version: a tick on the one that plays, the service and server, then
/// what the version is.
fn version_row(
    painter: &Painter,
    row: Rect,
    media: &Media,
    chosen: bool,
    service: &Origin,
    server: &str,
) {
    if chosen {
        painter.rect_filled(row, CornerRadius::same(8), theme::palette().wash(ROW_FILL));
        icon::paint(
            painter,
            Icon::Check,
            Size::Regular,
            pos2(row.min.x + 23.0, row.center().y),
            theme::palette().accent,
        );
    }
    let x = row.min.x + 46.0;
    let line = row.min.y + 20.0;
    let mut name_x = x + marks::paint_source(painter, service, x, line, 10.0) + 8.0;
    if server.is_empty() {
        name_x = x;
    }
    painter.text(
        pos2(name_x, line),
        egui::Align2::LEFT_CENTER,
        server,
        theme::bold(14.0),
        theme::palette().text,
    );
    let spec = version_badges(media).join("  ·  ");
    let mut job =
        LayoutJob::simple_singleline(spec, theme::medium(12.5), theme::palette().secondary);
    job.wrap.max_width = row.max.x - 12.0 - x;
    job.wrap.max_rows = 1;
    let spec = painter.layout_job(job);
    painter.galley(
        pos2(x, row.min.y + 42.0 - spec.rect.height() / 2.0),
        spec,
        theme::palette().secondary,
    );
}
