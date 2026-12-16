//! The library poster grid: one responsive card per item, its own paging, and
//! the chips that change what the next page asks for.
//!
//! [`show`] is the whole browsing screen: the header (section title plus the
//! server's own `totalSize`), the chips row (Sort from
//! `/library/sections/{key}/sorts` and the Unwatched toggle), the poster grid,
//! and the request for the next page when the scroll nears the last row drawn.
//! It answers with one [`Action`]: what to ask the worker for. Nothing here
//! talks to a server; paging, sort and watch-state travel as [`crate::watch::Cmd`]
//! messages, and only fields a captured answer names are read.

use egui::{Align, Vec2};

use plex_core::library::{Item, SortOption};

use crate::ui::settings::PosterSize;
use crate::ui::{chips, home, images, rail, theme};

/// Space between cards, in both directions.
pub const GAP: f32 = theme::GAP;
/// Poster height over width: Plex posters are 2:3.
pub const POSTER_RATIO: f32 = 1.5;
/// Items asked for per page.
pub const PAGE: usize = 60;
/// The last row drawn this close to the bottom of the visible area asks for the
/// next page.
pub const NEAR_END: f32 = 400.0;
/// The sort a section starts with when it offers one.
pub const DEFAULT_SORT_KEY: &str = "titleSort";
/// Kinds the grid opens into their children (a show's seasons, a season's
/// episodes) instead of playing.
pub const BROWSE_KINDS: [&str; 2] = ["show", "season"];
/// Kinds the grid plays.
pub const PLAY_KINDS: [&str; 4] = ["movie", "episode", "clip", "video"];

/// Clear space a page keeps on each side of its content: from the rail and
/// from the window's right edge, the same gutter `egui::Frame` gives the panel
/// these screens are drawn in.
const GUTTER: f32 = theme::PAGE_GUTTER;
/// Clear space between a poster and its title.
const POSTER_GAP: f32 = 10.0;
/// Clear space between a title and the year or episode line under it.
const TITLE_GAP: f32 = 2.0;
/// The height one title line is given: [`CAPTION_TITLE_ROWS`] of them are
/// reserved for every row, so a two-line title cannot push a card's meta line
/// below its neighbours'. [`title::title_lines`] clips a title to that many lines.
const TITLE_LINE: f32 = 18.0;
/// How many title lines a row reserves.
const CAPTION_TITLE_ROWS: usize = 2;
/// The height of one meta line (a year, or `S1 E7`).
const META_LINE: f32 = 16.0;
/// The caption block's own height: the reserved title lines, the gap between
/// title and meta, and the meta line.
const CAPTION_HEIGHT: f32 = CAPTION_TITLE_ROWS as f32 * TITLE_LINE + TITLE_GAP + META_LINE;

/// The card width band, `[min, max]`, one [`PosterSize`] lays out within: a
/// wider band only ever means a wider card, never a forced one. `Medium` is the
/// band the grid had before the setting existed.
#[must_use]
pub fn band(size: PosterSize) -> [f32; 2] {
    match size {
        PosterSize::Small => [110.0, 150.0],
        PosterSize::Medium => [160.0, 200.0],
        PosterSize::Large => [210.0, 280.0],
    }
}

/// The width `window` leaves the content of a page: less the `rail` panel and
/// less [`Self::GUTTER`] on each side. [`Self::columns`] and [`Self::card_width`]
/// lay their columns in exactly this width, which is how a page keeps its
/// gutters whoever drew the panel around it.
#[must_use]
pub fn content_width(window: f32, rail: f32) -> f32 {
    (window - rail - 2.0 * GUTTER).max(0.0)
}

/// Every row's height for `available` points of width at `size`: the 2:3 poster
/// at the columns' card width, [`Self::POSTER_GAP`], and the caption block's
/// reserved lines. [`Self::show`] lays its rows at exactly this and
/// [`Self::poster`] draws its card at exactly this, so a two-line title never
/// moves a row out of line with its neighbours.
#[must_use]
pub fn row_height(available: f32, size: PosterSize) -> f32 {
    poster_size(card_width(available, size)).y + POSTER_GAP + CAPTION_HEIGHT
}

/// Columns for `available` points of width at `size`: as many cards as fit at
/// that size's narrowest width with [`Self::GAP`] between them.
#[must_use]
pub fn columns(available: f32, size: PosterSize) -> usize {
    let [min, _] = band(size);
    if !available.is_finite() || available <= 0.0 {
        return 1;
    }
    let fit = ((available + GAP) / (min + GAP)).floor();
    if fit < 1.0 {
        return 1;
    }
    fit as usize
}

/// The width `columns(available, size)` cards take in `available` points: the
/// columns share the space evenly, clamped to that size's [`Self::band`].
#[must_use]
pub fn card_width(available: f32, size: PosterSize) -> f32 {
    let [min, max] = band(size);
    let columns = columns(available, size);
    let each = (available - (columns - 1) as f32 * GAP) / columns as f32;
    each.clamp(min, max)
}

/// The 2:3 poster box of a card `width` wide.
#[must_use]
pub fn poster_size(width: f32) -> Vec2 {
    Vec2::new(width, width * POSTER_RATIO)
}

/// How many rows an answer holds, in words: one row is one item. A section's
/// own total is used when the server gave one, so a paged answer is not misread
/// as its first page.
#[must_use]
pub fn item_count(count: u64) -> String {
    format!("{count} item{}", if count == 1 { "" } else { "s" })
}

/// One grid card, mapped from what the server named for that item.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub rating_key: Option<String>,
    pub title: String,
    /// The server's own `type` (`movie`, `show`, `season`, `episode`).
    pub kind: String,
    /// The caption's second line: a movie's or show's `year`, an episode's
    /// `S{parentIndex} E{index}`, a season's `leafCount`. Empty when the answer
    /// named none of those.
    pub subtitle: String,
    pub thumb: Option<String>,
    /// A show's or season's unwatched leaves (`leafCount` less
    /// `viewedLeafCount`), drawn as the top-right badge. `None` draws no badge.
    pub unwatched: Option<u64>,
    /// Where to open it, in seconds: the server names `viewOffset` in
    /// milliseconds.
    pub start: Option<f64>,
}

/// The 2:3 artwork a card of this kind draws. An episode's own `thumb` is its
/// 16:9 still, which a poster card would crop to its middle, so an episode
/// (in search results, say) shows its show's poster, else its season's.
fn card_art<'a>(item: &'a Item, kind: &str) -> Option<&'a str> {
    if kind == "episode" {
        return item
            .grandparent_thumb
            .as_deref()
            .or(item.parent_thumb.as_deref())
            .or(item.thumb.as_deref());
    }
    item.thumb.as_deref()
}

impl Card {
    #[must_use]
    pub fn from_item(item: &Item) -> Self {
        let kind = item.kind.clone().unwrap_or_default();
        Self {
            rating_key: item.rating_key.clone(),
            title: item
                .title
                .clone()
                .unwrap_or_else(|| "(untitled)".to_owned()),
            subtitle: subtitle(item, &kind),
            thumb: card_art(item, &kind).map(str::to_owned),
            unwatched: unwatched(item, &kind),
            start: home::resume_start(item),
            kind,
        }
    }

    /// The grid opens this card into its children.
    #[must_use]
    pub fn browsable(&self) -> bool {
        BROWSE_KINDS.contains(&self.kind.as_str())
    }

    /// The grid plays this card.
    #[must_use]
    pub fn playable(&self) -> bool {
        PLAY_KINDS.contains(&self.kind.as_str())
    }
}

/// The caption's second line, from the fields this kind of row names.
fn subtitle(item: &Item, kind: &str) -> String {
    match kind {
        "episode" => match (item.parent_index, item.index) {
            (Some(parent), Some(index)) => format!("S{parent} E{index}"),
            (_, Some(index)) => format!("E{index}"),
            _ => String::new(),
        },
        "season" => item
            .leaf_count
            .map(|leaf| format!("{leaf} episode{}", if leaf == 1 { "" } else { "s" }))
            .unwrap_or_default(),
        _ => item.year.map(|year| year.to_string()).unwrap_or_default(),
    }
}

/// A show's or season's unwatched leaf count as the answer names it. `None` for
/// a kind that names no `leafCount`, which is what a movie row does: no captured
/// section answer names `viewCount` for a movie row, so a movie's own watch
/// state is never inferred here — only the [`Chips::unwatched`] filter the
/// server itself applied marks a leaf poster.
fn unwatched(item: &Item, kind: &str) -> Option<u64> {
    if !BROWSE_KINDS.contains(&kind) {
        return None;
    }
    item.leaf_count
        .map(|leaf| leaf.saturating_sub(item.viewed_leaf_count.unwrap_or(0)))
}

/// The mark one poster carries, decided from what the answer named.
#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    /// A show's or season's own unwatched `leafCount` difference.
    Count(u64),
    /// A leaf row (movie, episode, clip, video) the server only returned
    /// because the unwatched filter was on.
    Dot,
    /// Nothing: the answer named no watch state for this row.
    None,
}

/// The mark `card` gets while `unwatched_filter` is the filter in effect.
///
/// A count badge needs the `leafCount`/`viewedLeafCount` pair a show or season
/// row names. The dot is claimed only under the server's own `unwatched=1`
/// filter: no captured section answer names `viewCount` for a movie row, so a
/// movie's watch state is never inferred from its absence.
#[must_use]
pub fn marker(card: &Card, unwatched_filter: bool) -> Marker {
    match card.unwatched.filter(|count| *count > 0) {
        Some(count) => Marker::Count(count),
        None if unwatched_filter && card.playable() => Marker::Dot,
        None => Marker::None,
    }
}

/// The chips the grid browses with. Changing either reloads from the start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chips {
    /// The value sent as `sort`, in the form [`SortOption`] names it
    /// (`titleSort`, `originallyAvailableAt:desc`).
    pub sort: Option<String>,
    pub unwatched: bool,
}

/// The sort to start a section with: [`DEFAULT_SORT_KEY`] ascending when the
/// section names that sort, else the first sort it names in the direction that
/// option says it is normally shown in.
#[must_use]
pub fn default_sort(sorts: &[SortOption]) -> Option<String> {
    if let Some(title) = sorts.iter().find(|sort| sort.key == DEFAULT_SORT_KEY) {
        return Some(title.key.clone());
    }
    sorts.first().and_then(|sort| sort_value(sort, None))
}

/// The value to ask `option` for given the sort in effect: the other direction
/// when that option is already active, otherwise the direction the option names
/// as its own default. `None` when it names no reversed form to switch to.
#[must_use]
pub fn sort_value(option: &SortOption, current: Option<&str>) -> Option<String> {
    let reversed = option.desc_key.as_deref();
    if current == Some(&option.key) {
        return reversed.map(str::to_owned);
    }
    if current == reversed {
        return Some(option.key.clone());
    }
    if option.default_direction.as_deref() == Some("desc") {
        return reversed.map(str::to_owned);
    }
    Some(option.key.clone())
}

/// The [`SortOption`] one sort value names, matched on its ascending key or its
/// `:desc` key so a field is found whatever direction it is in effect in.
#[must_use]
pub fn sort_field<'a>(sort: Option<&str>, sorts: &'a [SortOption]) -> Option<&'a SortOption> {
    let value = sort?;
    sorts
        .iter()
        .find(|option| option.key == value || option.desc_key.as_deref() == Some(value))
}

/// What the Sort chip says: the field in effect, or just `Sort` before a section
/// names one. The direction is its own control, so the field is named once.
#[must_use]
pub fn sort_label(sort: Option<&str>, sorts: &[SortOption]) -> String {
    match sort_field(sort, sorts) {
        Some(option) => format!(
            "Sort: {}",
            option.title.clone().unwrap_or_else(|| option.key.clone())
        ),
        None => sort.unwrap_or("Sort").to_owned(),
    }
}

/// The other direction for the sort in effect, as the section names it: the
/// `:desc` key of a field currently ascending, the plain key when it is
/// descending. `None` when no field the section lists is in effect.
#[must_use]
pub fn flip_sort(current: Option<&str>, sorts: &[SortOption]) -> Option<String> {
    let value = current?;
    sort_field(current, sorts).and_then(|option| sort_value(option, Some(value)))
}

/// The word the order chip shows for the sort in effect.
///
/// Spelled out rather than drawn: egui's bundled proportional fonts name no
/// arrow glyph.
#[must_use]
pub fn sort_direction(current: Option<&str>) -> &'static str {
    if current.is_some_and(|value| value.ends_with(":desc")) {
        "Descending"
    } else {
        "Ascending"
    }
}

/// What the user, or the scroll, asked the grid for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Open the card at this index of the list [`View`] showed.
    Open(usize),
    /// Browse with this sort value, from the start.
    Sort(Option<String>),
    /// Browse with this watch-state filter, from the start.
    Unwatched(bool),
    /// Fetch the next page.
    Next,
    /// The keyboard selection the arrows moved, in this list's own indexes.
    /// `None` means the arrow left the grid.
    Select(Option<usize>),
}

/// The index of a card the grid opens, or `None` when it opens nothing: an
/// answer naming no `ratingKey`, or a kind in neither kind list.
#[must_use]
pub fn open(card: &Card, index: usize) -> Option<Action> {
    card.rating_key.as_ref()?;
    if card.browsable() || card.playable() {
        Some(Action::Open(index))
    } else {
        None
    }
}

/// Which way an arrow moves the keyboard selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// The card one arrow selects among `count` cards laid out in `columns`, from
/// `current` (index 0 is the first card): a pure rule the screens keep in their
/// own state so navigation does not depend on which rows egui happened to lay
/// out this frame. `None` means the arrow leaves the grid; with nothing
/// selected yet any arrow selects the first card.
#[must_use]
pub fn move_focus(
    columns: usize,
    count: usize,
    current: Option<usize>,
    arrow: Arrow,
) -> Option<usize> {
    let columns = i64::try_from(columns.max(1)).unwrap_or(i64::MAX);
    let last = i64::try_from(count.saturating_sub(1)).unwrap_or(i64::MAX);
    let current = match current {
        Some(index) => i64::try_from(index).unwrap_or(i64::MAX),
        None => return if count == 0 { None } else { Some(0) },
    };
    if current > last {
        return None;
    }
    let next = match arrow {
        Arrow::Left => current - 1,
        Arrow::Right => current + 1,
        Arrow::Up => current - columns,
        Arrow::Down => current + columns,
    };
    if next < 0 || next > last {
        return None;
    }
    usize::try_from(next).ok()
}

/// The browsing screen to draw.
pub struct View<'a> {
    pub cards: &'a [Card],
    /// The rail entry's title.
    pub title: String,
    /// The container's `totalSize`. `None` counts what the answer returned.
    pub total: Option<u64>,
    pub more: bool,
    pub chips: Chips,
    pub sorts: &'a [SortOption],
    /// A page is already in flight, so the grid does not ask again.
    pub paging: bool,
    /// The poster band to lay the cards out with.
    pub size: PosterSize,
    /// The card keyboard navigation has selected, if any.
    pub focus: Option<usize>,
    /// Read the arrow keys and Enter for the card selection. A screen that
    /// draws its own cards (the Search sections) turns this off so one screen
    /// reads the keys once.
    pub navigate: bool,
    /// A text field holds the keyboard focus, so the arrows and Backspace belong
    /// to it and not to the cards.
    pub typing: bool,
}

/// Draw [`View`] and answer what to ask the worker for, if anything.
///
/// `playing` disables card clicks while the player window has an item open.
pub fn show(
    ui: &mut egui::Ui,
    view: View<'_>,
    artwork: &mut images::Artwork,
    playing: bool,
) -> Option<Action> {
    header(ui, &view);
    if let Some(action) = chips_row(ui, &view.chips, view.sorts) {
        return Some(action);
    }

    // The grid holds its own gutters rather than trusting the panel it was put
    // in: columns, card width and row height all come from the width that keeps
    // a gutter clear on each side of the window.
    let gutters = content_width(ui.ctx().content_rect().width(), rail::WIDTH);
    let width = ui.available_width().min(gutters);
    let columns = columns(width, view.size);
    let card_width = card_width(width, view.size);
    let row_h = row_height(width, view.size);
    let per_row = columns.max(1);
    let rows = view.cards.len().div_ceil(per_row);
    // The keyboard's selection and egui's focus are kept on the same card.
    // The selection is this screen's (a card in a row not laid out can hold
    // it); the focus is what Tab and the focus engine move. Whichever moved
    // last wins: a focus that has gone to a chip or the rail lets go of the
    // selection, and a focus that arrives on a card becomes it.
    let state_id = egui::Id::new("library-grid-focus");
    let last: Seen = ui
        .ctx()
        .data(|data| data.get_temp(state_id))
        .unwrap_or_default();
    let held = ui.ctx().memory(|memory| memory.focused());
    // Coming back to a library puts the selection on the card it was left
    // on, wherever the focus is while the page loads (on the rail's row, on
    // a chip): until that card has the focus, the selection is not given up.
    let left_id = egui::Id::new(("library-grid-left-on", view.title.as_str()));
    let returning = (view.navigate
        && view.focus.is_none()
        && last.restoring.is_none()
        && crate::ui::tenfoot::opening(ui.ctx()))
    .then(|| {
        let key: String = ui.ctx().data(|data| data.get_temp(left_id))?;
        view.cards
            .iter()
            .position(|card| card.rating_key.as_deref() == Some(key.as_str()))
    })
    .flatten();
    let restoring = last
        .restoring
        .filter(|index| view.focus == Some(*index))
        .or(returning);
    let elsewhere =
        restoring.is_none() && held.is_some_and(|id| last.card.map(|(seen, _)| seen) != Some(id));
    let selection = view
        .focus
        .filter(|index| !elsewhere && *index < view.cards.len());
    let mut opened = (view.navigate && !elsewhere)
        .then(|| {
            let keys = Keys {
                columns,
                selection,
                from: last.card.map(|(id, _)| id),
                page_rows: last.page_rows.max(1),
            };
            keyboard_action(ui, &view, keys, playing)
        })
        .flatten();
    let mark = view.chips.unwatched;
    // Every card has the same fixed size, so only the rows in view are laid out
    // and only their posters are asked for: a 1,600-item library costs what one
    // screenful costs, and the texture cache never holds more than it can show.
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("library-page", view.title.as_str()))
        .auto_shrink([false; 2]);
    // A selection the keys moved to a row out of view is scrolled to: the
    // row is not laid out, so it cannot ask to be shown itself.
    let pitch = row_h + ui.spacing().item_spacing.y;
    if let Some(index) = selection.filter(|index| last.revealed != Some(*index)) {
        let top = (index / per_row) as f32 * pitch;
        let margin = if crate::ui::tenfoot::active(ui.ctx()) {
            REVEAL_MARGIN[1]
        } else {
            REVEAL_MARGIN[0]
        };
        let [offset, viewport] = last.scroll;
        if viewport > 0.0 {
            if let Some(to) =
                crate::ui::tenfoot::nav::reveal_offset(offset, viewport, top, top + row_h, margin)
            {
                area = area.vertical_scroll_offset(to);
            }
        }
    }
    let mut seen = None;
    let area = area.show_rows(ui, row_h, rows, |ui, visible| {
        for row in visible {
            let first = row * per_row;
            let Some(chunk) = view
                .cards
                .get(first..(first + per_row).min(view.cards.len()))
            else {
                continue;
            };
            // A row is named by its number, so a card keeps one id however
            // far the grid has scrolled: the focus and the screen's memory of
            // it hold while rows above come and go.
            ui.push_id(("grid-row", row), |ui| {
                // Cards hang from the row's top edge, so a two-line title never
                // pushes its poster out of line with its neighbours.
                ui.with_layout(egui::Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (i, card) in chunk.iter().enumerate() {
                        let index = first + i;
                        let id = card_id(ui.id(), card);
                        // The first card is where the focus starts, unless
                        // the selection is on its way back to another.
                        if index == 0 && restoring.is_none() {
                            crate::ui::tenfoot::default_focus_id(ui.ctx(), id);
                        }
                        let focused = match selection {
                            Some(selected) => selected == index,
                            None => held == Some(id) && ui.input(|i| i.focused),
                        };
                        if focused {
                            seen = Some((id, index));
                        }
                        let clicked = poster(
                            ui,
                            artwork,
                            card,
                            [card_width, row_h],
                            playing,
                            mark,
                            focused,
                        );
                        if clicked && opened.is_none() {
                            opened = open(card, index);
                        }
                    }
                });
            });
        }
    });
    let visible_rows = (area.inner_rect.height() / pitch).floor().max(1.0) as usize;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            state_id,
            Seen {
                card: seen,
                // Done once the card it was for holds the selection in view.
                restoring: restoring.filter(|index| seen.map(|(_, at)| at) != Some(*index)),
                revealed: selection,
                scroll: [area.state.offset.y, area.inner_rect.height()],
                page_rows: visible_rows,
            },
        );
    });
    // The focus arrived on a card by Tab, by the focus engine or by coming
    // back to this page: that card is the selection now. And a focus that
    // left for a chip or the rail takes the selection with it.
    if let Some(key) = selection
        .and_then(|index| view.cards.get(index))
        .and_then(|card| card.rating_key.clone())
    {
        ui.ctx().data_mut(|data| data.insert_temp(left_id, key));
    }
    if opened.is_none() && view.navigate {
        if let Some(index) = returning {
            return Some(Action::Select(Some(index)));
        }
        match seen {
            Some((_, index)) if view.focus != Some(index) => {
                opened = Some(Action::Select(Some(index)));
            }
            None if elsewhere && view.focus.is_some() => opened = Some(Action::Select(None)),
            _ => {}
        }
    }
    // Of the content the area has laid out, how much is still below the
    // viewport: full content height, less what was scrolled past, less what the
    // viewport shows. All three come from the same `ScrollAreaOutput`.
    let hidden = area.content_size.y - area.state.offset.y - area.inner_rect.height();
    let next = view.more && !view.paging && hidden <= NEAR_END;

    opened.or({
        if next {
            Some(Action::Next)
        } else {
            None
        }
    })
}

/// The section title beside the count the server gave it.
fn header(ui: &mut egui::Ui, view: &View<'_>) {
    ui.horizontal(|ui| {
        crate::ui::legible::label(ui, theme::strong(view.title.clone()).size(theme::H1_SIZE));
        let shown = item_count(match view.total {
            Some(total) => total,
            None => view.cards.len() as u64,
        });
        crate::ui::legible::label(ui, theme::meta_text(shown));
    });
}

/// The chips row: the Sort chip over the section's own `/sorts` options, the
/// order chip that reverses whichever field is in effect, and the Unwatched
/// toggle. The menu names each field once and checks the one in effect; the
/// direction never rides along on the field's name.
fn chips_row(ui: &mut egui::Ui, state: &Chips, sorts: &[SortOption]) -> Option<Action> {
    let label = sort_label(state.sort.as_deref(), sorts);
    let order = sort_direction(state.sort.as_deref());
    let descending = order == "Descending";
    // Only a field this section lists can be reversed: an order chip would
    // otherwise offer a sort the server never named.
    let order_action =
        flip_sort(state.sort.as_deref(), sorts).map(|value| Action::Sort(Some(value)));
    let mut action = None;
    // One row for the arrows, between the rail and the posters under it.
    crate::ui::tenfoot::enter(ui.ctx(), "grid-chips", crate::ui::tenfoot::Group::row());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = chips::GAP;
        let sort_chip = chips::slot(ui, &label);
        let order_chip = order_action.is_some().then(|| chips::slot(ui, order));
        let unwatched_hit = chips::toggle(
            ui,
            "Unwatched",
            state.unwatched,
            "Ask the server for only what it says is unwatched",
        );

        let menu_open = chips::menu(&sort_chip, |ui| {
            if sorts.is_empty() {
                ui.label(theme::meta_text("This library named no sorts."));
                return;
            }
            let active = sort_field(state.sort.as_deref(), sorts).map(|option| &option.key);
            for option in sorts {
                // The value this row would ask for. `None` when the field is
                // already in effect and the section names no reversed form of
                // it: the row still names the field and still reads as checked,
                // and clicking it asks for nothing new.
                let value = sort_value(option, state.sort.as_deref());
                let title = option.title.as_deref().unwrap_or(&option.key);
                if chips::menu_row(ui, title, active == Some(&option.key)) {
                    if let Some(sort) = value {
                        action = Some(Action::Sort(Some(sort)));
                    }
                    ui.close();
                }
            }
        });
        if let Some(chip) = &order_chip {
            // The grid can only ask for one page per frame, so a sort taken
            // from the menu wins over the order chip in the same frame.
            if action.is_none()
                && chip
                    .response
                    .clone()
                    .on_hover_text("Reverse the order of the sort in effect")
                    .clicked()
            {
                action = order_action.clone();
            }
            chips::paint(ui, chip, order, descending, false);
        }
        if unwatched_hit && action.is_none() {
            action = Some(Action::Unwatched(!state.unwatched));
        }
        chips::paint(ui, &sort_chip, &label, state.sort.is_some(), menu_open);
    });
    crate::ui::tenfoot::leave(ui.ctx());
    action
}

/// What the grid knew of its own focus when it was last drawn.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    /// The card that held the selection or the focus, and its index, while
    /// its row was laid out.
    card: Option<(egui::Id, usize)>,
    /// The card the selection is being put back on after the page was
    /// returned to, until it holds it.
    restoring: Option<usize>,
    /// The selection the grid last made sure was in view.
    revealed: Option<usize>,
    /// The scroll offset and the viewport's height.
    scroll: [f32; 2],
    /// How many whole rows the viewport showed.
    page_rows: usize,
}

/// How far clear of the grid's edges a row the keys moved to is brought, at
/// a desk and in a ten-foot layout.
const REVEAL_MARGIN: [f32; 2] = [12.0, 28.0];

/// What the keys need to know of the grid as it was last drawn.
struct Keys {
    columns: usize,
    /// The selection in effect this frame.
    selection: Option<usize>,
    /// The selected card's own id, to leave the grid from.
    from: Option<egui::Id>,
    /// How many rows PageUp and PageDown move.
    page_rows: usize,
}

/// Where a key moves the selection among `count` cards in `columns`, and
/// whether it leaves the grid instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// The selection goes to this card.
    To(usize),
    /// Nothing lies that way inside the grid, and the selection stays.
    Stay,
    /// The focus leaves the grid that way: to the chips above it, or to the
    /// rail beside it.
    Leave(Arrow),
}

/// One arrow's answer for a grid whose focus can leave it.
///
/// [`move_focus`] is the rule inside the grid. At its edges: Up from the
/// first row leaves for the chips; Down from a row above the last, where the
/// last is short and has no card straight below, goes to the last card; Down
/// from the last row and Right from the last card stay. `edge_left` is the
/// ten-foot rule that Left at the first column leaves for the rail; at a
/// desk Left there wraps to the row above, as it always has.
#[must_use]
pub fn arrow_move(
    columns: usize,
    count: usize,
    current: Option<usize>,
    arrow: Arrow,
    edge_left: bool,
) -> Move {
    let columns = columns.max(1);
    let Some(at) = current.filter(|index| *index < count) else {
        return match move_focus(columns, count, None, arrow) {
            Some(first) => Move::To(first),
            None => Move::Stay,
        };
    };
    if arrow == Arrow::Left && edge_left && at % columns == 0 {
        return Move::Leave(Arrow::Left);
    }
    match move_focus(columns, count, Some(at), arrow) {
        Some(next) => Move::To(next),
        None if arrow == Arrow::Up => Move::Leave(Arrow::Up),
        None if arrow == Arrow::Down && at / columns < (count - 1) / columns => Move::To(count - 1),
        None => Move::Stay,
    }
}

/// Where Home, End, PageUp and PageDown move the selection: the first and
/// the last card, and `page_rows` rows up or down in the same column,
/// stopping at the first and the last row.
#[must_use]
pub fn page_move(
    columns: usize,
    count: usize,
    current: Option<usize>,
    key: PageKey,
    page_rows: usize,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let columns = columns.max(1);
    let at = current.filter(|index| *index <= last).unwrap_or(0);
    let step = columns.saturating_mul(page_rows.max(1));
    let to = match key {
        PageKey::Home => 0,
        PageKey::End => last,
        PageKey::Up => {
            let rows_up = (at / columns).min(page_rows.max(1));
            at - rows_up * columns
        }
        PageKey::Down => {
            let to = at.saturating_add(step);
            if to <= last {
                to
            } else {
                // The same column in the last row that has one, else the end.
                let column = at % columns;
                let in_last = (last / columns) * columns + column;
                if in_last <= last {
                    in_last
                } else {
                    last
                }
            }
        }
    };
    Some(to)
}

/// The keys that move a selection further than one card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKey {
    Home,
    End,
    Up,
    Down,
}

/// The arrow and Enter the browsing screen answers with: an arrow moves the
/// selection with [`arrow_move`] (only the grid knows its own columns and card
/// count), Enter acts on the selected card through [`open`], which is the same
/// answer a click on that card gives.
fn keyboard_action(ui: &egui::Ui, view: &View<'_>, keys: Keys, playing: bool) -> Option<Action> {
    // While a text field holds the keyboard focus the arrows move its caret and
    // Backspace edits it; Alt+Left belongs to the screen's Back.
    let alt = ui.input(|i| i.modifiers.alt);
    let count = view.cards.len();
    if !view.typing && !alt {
        for (key, arrow) in [
            (egui::Key::ArrowLeft, Arrow::Left),
            (egui::Key::ArrowRight, Arrow::Right),
            (egui::Key::ArrowUp, Arrow::Up),
            (egui::Key::ArrowDown, Arrow::Down),
        ] {
            if !ui.input(|i| i.key_pressed(key)) {
                continue;
            }
            let edge_left = crate::ui::tenfoot::active(ui.ctx());
            return match arrow_move(keys.columns, count, keys.selection, arrow, edge_left) {
                Move::To(index) => Some(Action::Select(Some(index))),
                Move::Stay => None,
                Move::Leave(way) => {
                    let dir = match way {
                        Arrow::Left => crate::ui::tenfoot::Dir::Left,
                        Arrow::Right => crate::ui::tenfoot::Dir::Right,
                        Arrow::Up => crate::ui::tenfoot::Dir::Up,
                        Arrow::Down => crate::ui::tenfoot::Dir::Down,
                    };
                    // The focus engine finds what lies that way; the grid
                    // lets go of its selection once the focus has left.
                    if let Some(from) = keys.from {
                        crate::ui::tenfoot::exit(ui.ctx(), from, dir);
                    }
                    None
                }
            };
        }
        for (key, page) in [
            (egui::Key::Home, PageKey::Home),
            (egui::Key::End, PageKey::End),
            (egui::Key::PageUp, PageKey::Up),
            (egui::Key::PageDown, PageKey::Down),
        ] {
            if ui.input(|i| i.key_pressed(key)) {
                return page_move(keys.columns, count, keys.selection, page, keys.page_rows)
                    .map(|index| Action::Select(Some(index)));
            }
        }
    }
    if !playing && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        if let Some((index, card)) = keys
            .selection
            .and_then(|index| view.cards.get(index).map(|card| (index, card)))
        {
            return open(card, index);
        }
    }
    None
}

/// The id a card's click box is registered under, so the keyboard selection
/// and the card's own focus are the same card.
#[must_use]
fn card_id(grid: egui::Id, card: &Card) -> egui::Id {
    grid.with(("grid-card", card.rating_key.as_deref().unwrap_or_default()))
}

#[path = "grid/poster.rs"]
mod poster;
pub(crate) use poster::poster;

#[path = "grid/title.rs"]
mod title;

#[cfg(test)]
#[path = "grid/tests.rs"]
mod tests;
