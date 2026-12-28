//! The sidebar: the app's navigation and its search field, a frosted strip
//! attached to the window's left edge.
//!
//! The sidebar, not a per-screen button, is what changes the visible screen,
//! so [`entries`] builds the entry list once from every library this install can
//! browse and [`show`] paints it: the source switcher and Home at the top, each
//! source's libraries grouped under one header naming that server, Settings at
//! the foot. Search is a field under the wordmark, not an entry: its text is
//! the query the Search screen answers.
//!
//! Below [`crate::ui::theme::layout::COMPACT_BELOW`] and in the TV layout the
//! rail is a [`COMPACT_WIDTH`] strip of icons instead ([`Placement::compact`]):
//! the mark, a button that widens it back to the full rail, Search, Home, one
//! button per server whose menu lists its libraries, and Settings. Each icon
//! names itself in a tooltip and takes Tab and Enter as the full rows do.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Ui};

use crate::source::{Library, Origin};
use crate::ui::marks::icon::{self, Icon, Size};
use crate::ui::{brand, chips, controls, glass, marks, theme};

/// Sidebar width the shell reserves.
pub const WIDTH: f32 = 248.0;
/// The compact strip's width: an icon button and the padding either side.
pub const COMPACT_WIDTH: f32 = 64.0;
/// One icon button of the compact strip, square.
const ICON_BUTTON: f32 = 44.0;
/// Height of a main navigation row (Home, Settings).
pub const ROW_HEIGHT: f32 = 38.0;
/// Height of a library row under its server.
const SUB_HEIGHT: f32 = 32.0;
/// Vertical gap between rows.
pub const ROW_GAP: f32 = 2.0;
/// The search field's placeholder.
pub const SEARCH_HINT: &str = "Search everything";
/// The sidebar's own padding.
const PAD_X: f32 = 14.0;
/// The sidebar's top padding.
const PAD_TOP: f32 = 22.0;
/// A row's text inset from its left edge.
const INSET: f32 = 12.0;
/// The strength of the wash under the selected row: 9%.
const SELECTED: u8 = 23;
/// A row's corner radius, which its focus ring follows.
const RADIUS: f32 = theme::CARD_RADIUS_U8 as f32;
/// The strength of the wash under a hovered row: 5%.
const HOVER: u8 = 13;
/// The switcher's label when no single server is in front.
pub const ALL_SOURCES: &str = "All sources";

/// One navigation destination in the rail.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Entry {
    /// The landing screen (its hub rows arrive with the Home milestone).
    Home,
    /// One library section, keyed by its server-side library id.
    Section { id: String, title: String },
    /// An item's own detail page: its `/library/metadata` answer plus the
    /// `/children` read for it, keyed by `ratingKey`. Reached from a poster or
    /// card and left with Back.
    Detail { id: String, title: String },
    /// The Search screen the rail's [`Field`] opens. [`entries`] never lists
    /// it as a row, so that screen draws with no rail entry selected.
    Search,
    /// Settings (placeholder: nothing is editable yet).
    Settings,
    /// The Sources screen the Settings summary opens: every account and server
    /// this app can play from. [`entries`] never lists it, so while it is open
    /// the rail keeps Settings highlighted as the screen it belongs to.
    Sources,
}

impl Entry {
    /// The label the rail draws.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Home => "Home",
            Self::Search => "Search",
            Self::Settings => "Settings",
            Self::Sources => "Sources",
            Self::Section { title, .. } => title,
            Self::Detail { title, .. } => title,
        }
    }
}

/// Rail entries for every library this install can browse: Home first, then each
/// source's libraries in the order that source listed them, then Settings.
/// Search is not an entry: [`show`] draws its field under the wordmark.
#[must_use]
pub fn entries(libraries: &[Library]) -> Vec<Entry> {
    let mut list = Vec::with_capacity(libraries.len() + 2);
    list.push(Entry::Home);
    list.extend(libraries.iter().map(|library| Entry::Section {
        id: library.id.clone(),
        title: library.title.clone(),
    }));
    list.push(Entry::Settings);
    list
}

/// Where the rail's headers go: one per server, naming its source and itself, at
/// the index of the first of that server's libraries. Libraries of one server
/// that arrive in two runs get two headers, which is what the caller listed.
#[must_use]
pub fn headers(libraries: &[Library]) -> Vec<(usize, Origin, String)> {
    let mut built: Vec<(usize, Origin, String)> = Vec::new();
    for (index, library) in libraries.iter().enumerate() {
        let same = built.last().is_some_and(|(_, origin, server)| {
            *origin == library.origin && *server == library.server
        });
        if !same {
            built.push((index, library.origin.clone(), library.server.clone()));
        }
    }
    built
}

/// The rail's search field, shared with the Search screen's own field so the
/// query typed here is the query that screen answers.
pub struct Field<'a> {
    /// The query, the same [`String`] the Search screen's field edits.
    pub query: &'a mut String,
    /// What [`show`] last answered with. A change is judged against this, not
    /// against [`Self::query`]: egui writes this frame's keystrokes into that
    /// shared [`String`] while drawing the field, so comparing against it would
    /// only ever find leading or trailing whitespace.
    pub reported: &'a mut String,
    /// Ask for the keyboard focus this frame; [`show`] clears it once asked.
    pub focus: &'a mut bool,
    /// Set by [`show`]: the field held the keyboard focus while it was drawn.
    pub typed: bool,
}

/// One Jellyfin server as the switcher lists it.
pub struct SwitcherServer {
    /// The server's id, which its libraries carry.
    pub id: String,
    /// The name the server gave itself.
    pub name: String,
    /// Whether it listed its libraries this session.
    pub answering: bool,
}

/// What the source switcher at the top of the rail lists.
pub struct Switcher<'a> {
    /// The Plex account's servers by name, in the order
    /// [`Choice::Connect`] indexes; empty until the account listed them.
    pub plex: &'a [String],
    /// The connected Plex server's name; empty with none connected.
    pub connected: &'a str,
    /// The Jellyfin servers on file.
    pub jellyfin: &'a [SwitcherServer],
}

impl Switcher<'_> {
    /// The row's label: the one server in front, or [`ALL_SOURCES`] when the
    /// rail lists more than one.
    #[must_use]
    pub fn label(&self) -> &str {
        match (self.connected.is_empty(), self.jellyfin) {
            (false, []) => self.connected,
            (true, [only]) => &only.name,
            _ => ALL_SOURCES,
        }
    }

    /// The kind of the one server in front, whose mark the row carries; `None`
    /// when the row stands for several.
    #[must_use]
    pub fn front(&self) -> Option<Origin> {
        match (self.connected.is_empty(), self.jellyfin) {
            (false, []) => Some(Origin::Plex),
            (true, [only]) => Some(Origin::Jellyfin(only.id.clone())),
            _ => None,
        }
    }
}

/// What the user asked the rail for.
pub enum Choice {
    /// Show this entry.
    Go(Entry),
    /// Search for `query` (`submitted` says Enter committed it rather than a
    /// keystroke that the Search screen's own debounce will ask for).
    Search { query: String, submitted: bool },
    /// Connect to the Plex server at this index of [`Switcher::plex`].
    Connect(usize),
    /// Show this Jellyfin server's first library.
    Server(String),
    /// Open the Sources screen with its add panel up.
    AddSource,
    /// Open the Plex rooms panel beside this row.
    Rooms(Rect),
}

/// Where and how the rail is drawn this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    /// Draw the icon strip unless the user widened it.
    pub compact: bool,
    /// Clear space left of, above and below the rail, in points: the TV
    /// layout's safe area. With any, the rail is a floating rounded panel
    /// rather than a strip attached to the window's edges.
    pub inset: [f32; 3],
}

impl Placement {
    /// The width the rail's panel takes, its inset included, when it is
    /// drawn `widened` or not.
    #[must_use]
    pub fn width(&self, widened: bool) -> f32 {
        let rail = if self.compact && !widened {
            COMPACT_WIDTH
        } else {
            WIDTH
        };
        self.inset[0] + rail
    }
}

/// Whether the user widened the compact rail to its full rows. Kept per
/// window in egui's memory: it is a passing choice, not a setting.
#[must_use]
pub fn widened(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(widened_id()))
        .unwrap_or(false)
}

fn set_widened(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(widened_id(), on));
}

fn widened_id() -> egui::Id {
    egui::Id::new("rail-widened")
}

/// The width the rail took this frame, its inset included: what a screen
/// that places itself against the page (the status toast) starts from.
#[must_use]
pub fn drawn_width(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(drawn_id())).unwrap_or(WIDTH)
}

fn drawn_id() -> egui::Id {
    egui::Id::new("rail-drawn-width")
}

/// Draw the sidebar as a fixed-width left panel. Answers with what the user
/// chose this frame.
///
/// `current` is the screen being drawn (clicking its own row again is a no-op);
/// `section` is the row to light up, which for a drill-in is the library or
/// home screen it was reached from. `libraries` groups the library rows by
/// source, and `notes` names a source that has libraries this frame cannot list.
/// `rooms` counts the Plex Watch Together rooms the account is in; while there
/// are any, a row under the Plex server's libraries opens them.
#[allow(clippy::too_many_arguments)]
pub fn show(
    root: &mut Ui,
    entries: &[Entry],
    current: Option<&Entry>,
    section: Option<&Entry>,
    libraries: &[Library],
    notes: &[String],
    switcher: &Switcher<'_>,
    field: &mut Field<'_>,
    rooms: usize,
    placement: Placement,
) -> Option<Choice> {
    let ctx = root.ctx().clone();
    // The keyboard's way to search (`/`, Ctrl+K) needs the field, which only
    // the full rail has: it widens for it.
    if placement.compact && *field.focus {
        set_widened(&ctx, true);
    }
    let widened = placement.compact && widened(&ctx);
    let strip = placement.compact && !widened;
    let width = placement.width(widened);
    ctx.data_mut(|d| d.insert_temp(drawn_id(), width));
    let [inset_left, inset_top, inset_bottom] = placement.inset;
    let floating = inset_left > 0.0 || inset_top > 0.0;
    let mut choice = None;
    egui::Panel::left("plex-nav")
        .exact_size(width)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE)
        .show(root, |ui| {
            // The glass is added before anything the sidebar draws, so the blur
            // of the backdrop and hero art sits under its labels.
            let whole = ui.max_rect();
            let panel = Rect::from_min_max(
                pos2(whole.min.x + inset_left, whole.min.y + inset_top),
                pos2(whole.max.x, whole.max.y - inset_bottom),
            );
            if floating {
                // Inside a television's safe area the rail is its own
                // rounded pane, clear of every edge.
                glass::panel(
                    ui.painter(),
                    panel,
                    theme::CARD_RADIUS_U8 as f32 + 4.0,
                    theme::current().glass.rail,
                );
            } else {
                // Reaching one point past the window's left, top and bottom
                // edges, the glass's rim and sheen fall outside the window:
                // only the rule along its right edge is drawn.
                let glass = Rect::from_min_max(
                    panel.min - vec2(1.0, 1.0),
                    pos2(panel.max.x, panel.max.y + 1.0),
                );
                glass::panel(ui.painter(), glass, 0.0, theme::current().glass.rail);
                ui.painter().vline(
                    panel.right() - 0.5,
                    panel.y_range(),
                    egui::Stroke::new(1.0, theme::palette().rule()),
                );
            }
            let pad_x = if strip {
                (COMPACT_WIDTH - ICON_BUTTON) / 2.0
            } else {
                PAD_X
            };
            let inner = Rect::from_min_max(
                pos2(panel.min.x + pad_x, panel.min.y + PAD_TOP),
                pos2(panel.max.x - pad_x, panel.max.y - 18.0),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            let rows = Rows {
                entries,
                current,
                section,
                libraries,
                notes,
                switcher,
                rooms,
            };
            choice = if strip {
                compact_contents(&mut child, &rows, field)
            } else {
                contents(&mut child, &rows, field, placement.compact)
            };
        });
    // A destination chosen from the widened rail puts it away again, so the
    // page gets its room back; searching keeps it open for the field.
    if widened
        && matches!(
            choice,
            Some(
                Choice::Go(_)
                    | Choice::Server(_)
                    | Choice::Connect(_)
                    | Choice::AddSource
                    | Choice::Rooms(_)
            )
        )
    {
        set_widened(&ctx, false);
    }
    choice
}

/// What the rail lists, as [`show`] was given it.
#[derive(Clone, Copy)]
struct Rows<'a> {
    entries: &'a [Entry],
    current: Option<&'a Entry>,
    section: Option<&'a Entry>,
    libraries: &'a [Library],
    notes: &'a [String],
    switcher: &'a Switcher<'a>,
    rooms: usize,
}

/// The sidebar's rows, top to bottom, inside its padding. `narrowable` adds
/// the button that puts a widened compact rail back to its strip.
fn contents(
    ui: &mut Ui,
    rows: &Rows<'_>,
    field: &mut Field<'_>,
    narrowable: bool,
) -> Option<Choice> {
    let Rows {
        entries,
        current,
        section,
        libraries,
        notes,
        switcher,
        rooms,
    } = *rows;
    let mut choice = None;
    // The focus engine's view of the shell: which screen is on show, so each
    // remembers its own focus, and the rail as one column beside the page,
    // entered at the row of the screen on show and walled at both ends.
    crate::ui::tenfoot::screen(ui.ctx(), current);
    crate::ui::tenfoot::enter(
        ui.ctx(),
        "rail",
        crate::ui::tenfoot::Group::column()
            .sealed()
            .chrome()
            .remembering(),
    );
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    let (logo, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    brand::wordmark(ui.painter(), logo.min.x + 8.0, logo.min.y + 16.0, 20.0);
    if narrowable {
        let button = Rect::from_center_size(
            pos2(logo.max.x - ICON_BUTTON / 2.0 + 6.0, logo.min.y + 16.0),
            vec2(ICON_BUTTON - 8.0, ICON_BUTTON - 8.0),
        );
        let response = ui
            .interact(button, ui.id().with("rail-narrow"), Sense::click())
            .on_hover_text("Make the sidebar narrow");
        let response = crate::ui::cards::pointer(response);
        icon_face(ui, &response, Icon::ChevronLeft, false);
        if response.clicked() {
            set_widened(ui.ctx(), false);
        }
    }
    if let Some(asked) = switch_row(ui, switcher) {
        choice = Some(asked);
    }
    ui.add_space(6.0);
    let searching = matches!(current, Some(Entry::Search));
    if let Some((query, submitted)) = search_field(ui, field, searching) {
        choice = Some(Choice::Search { query, submitted });
    }
    ui.add_space(12.0);
    let mut go = |entry: &Entry, clicked: bool| {
        if clicked && current != Some(entry) {
            choice = Some(Choice::Go(entry.clone()));
        }
    };
    for entry in entries.iter().filter(|e| matches!(e, Entry::Home)) {
        go(
            entry,
            nav_row(ui, entry.label(), Icon::Home, section == Some(entry)),
        );
    }
    // One header per server, drawn once above that server's own rows.
    let rows: Vec<&Entry> = entries
        .iter()
        .filter(|e| matches!(e, Entry::Section { .. }))
        .collect();
    let headers = headers(libraries);
    let mut opened = None;
    for index in 0..libraries.len() {
        if let Some((_, origin, server)) = headers.iter().find(|(start, _, _)| *start == index) {
            caption(ui, origin, server);
        }
        if let Some(entry) = rows.get(index) {
            go(entry, sub_row(ui, entry.label(), section == Some(entry)));
        }
        let last_plex = libraries
            .get(index)
            .is_some_and(|l| l.origin == Origin::Plex)
            && libraries
                .get(index + 1)
                .is_none_or(|next| next.origin != Origin::Plex);
        if last_plex && rooms > 0 {
            let row = sub_response(ui, &format!("Watch together · {rooms}"), false);
            if row.clicked() {
                opened = Some(Choice::Rooms(row.rect));
            }
        }
    }
    let jellyfin_headered = headers
        .iter()
        .any(|(_, origin, _)| matches!(origin, Origin::Jellyfin(_)));
    if !notes.is_empty() && !jellyfin_headered {
        caption(ui, &Origin::Jellyfin(String::new()), "");
    }
    for note in notes {
        note_row(ui, note);
    }
    let footer = ROW_HEIGHT + 12.0 + ROW_GAP;
    let rest = (ui.available_height() - footer).max(0.0);
    ui.add_space(rest);
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.top(),
        egui::Stroke::new(1.0, theme::palette().rule()),
    );
    for entry in entries.iter().filter(|e| matches!(e, Entry::Settings)) {
        go(
            entry,
            nav_row(ui, entry.label(), Icon::Settings, section == Some(entry)),
        );
    }
    crate::ui::tenfoot::leave(ui.ctx());
    choice.or(opened)
}

/// The compact strip, top to bottom: the mark, the button that widens the
/// rail, Search, Home, one button per server (its menu lists the server's
/// libraries, and the Plex server's rooms), and Settings at the foot.
fn compact_contents(ui: &mut Ui, rows: &Rows<'_>, field: &mut Field<'_>) -> Option<Choice> {
    let Rows {
        entries,
        current,
        section,
        libraries,
        notes: _,
        switcher: _,
        rooms,
    } = *rows;
    let mut choice = None;
    // The strip is the same column to the focus engine as the full rail:
    // beside the page, entered at the button of the screen on show.
    crate::ui::tenfoot::screen(ui.ctx(), current);
    crate::ui::tenfoot::enter(
        ui.ctx(),
        "rail",
        crate::ui::tenfoot::Group::column()
            .sealed()
            .chrome()
            .remembering(),
    );
    ui.spacing_mut().item_spacing.y = ROW_GAP + 4.0;
    let (logo, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let size = 26.0;
    let left = logo.center().x - size / 2.0;
    brand::mark(ui.painter(), left, logo.min.y + 16.0, size);

    let widen = icon_button(ui, Icon::ChevronRight, false, "Show the full sidebar");
    if widen.clicked() {
        set_widened(ui.ctx(), true);
    }
    // Search needs the field: it widens the rail with the focus in the field.
    let searching = matches!(current, Some(Entry::Search));
    let search = icon_button(ui, Icon::Search, searching, "Search everything");
    if search.clicked() {
        set_widened(ui.ctx(), true);
        *field.focus = true;
        if !searching {
            choice = Some(Choice::Go(Entry::Search));
        }
    }
    ui.add_space(8.0);
    for entry in entries.iter().filter(|e| matches!(e, Entry::Home)) {
        let home = icon_button(ui, Icon::Home, section == Some(entry), entry.label());
        if home.clicked() && current != Some(entry) {
            choice = Some(Choice::Go(entry.clone()));
        }
    }
    let rows: Vec<&Entry> = entries
        .iter()
        .filter(|e| matches!(e, Entry::Section { .. }))
        .collect();
    let groups = headers(libraries);
    for (group, (start, origin, server)) in groups.iter().enumerate() {
        let end = groups
            .get(group + 1)
            .map_or(libraries.len(), |(next, _, _)| *next);
        let held: Vec<&Entry> = (*start..end).filter_map(|i| rows.get(i).copied()).collect();
        let lit = held.iter().any(|entry| section == Some(*entry));
        if let Some(asked) = server_button(ui, origin, server, &held, lit, section, rooms) {
            choice = Some(asked);
        }
    }
    let footer = ICON_BUTTON + 12.0 + ROW_GAP;
    let rest = (ui.available_height() - footer).max(0.0);
    ui.add_space(rest);
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.top(),
        egui::Stroke::new(1.0, theme::palette().rule()),
    );
    for entry in entries.iter().filter(|e| matches!(e, Entry::Settings)) {
        let settings = icon_button(ui, Icon::Settings, section == Some(entry), entry.label());
        if settings.clicked() && current != Some(entry) {
            choice = Some(Choice::Go(entry.clone()));
        }
    }
    crate::ui::tenfoot::leave(ui.ctx());
    choice
}

/// One server of the compact strip: its mark, lit when one of its libraries
/// is in view, and a menu of those libraries (and, for Plex, the rooms the
/// account is in).
fn server_button(
    ui: &mut Ui,
    origin: &Origin,
    server: &str,
    held: &[&Entry],
    lit: bool,
    section: Option<&Entry>,
    rooms: usize,
) -> Option<Choice> {
    let name = if server.is_empty() {
        origin.label()
    } else {
        server
    };
    let response = ui
        .allocate_response(vec2(ICON_BUTTON, ICON_BUTTON), Sense::click())
        .on_hover_text(format!("{name}: libraries"));
    let slot = chips::Slot {
        rect: response.rect,
        response: crate::ui::cards::pointer(response),
    };
    let mut choice = None;
    let open = chips::menu(&slot, |ui| {
        // As wide as a full rail's row, not as the page beside the strip.
        ui.set_width(WIDTH - 2.0 * PAD_X);
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        menu_caption(ui, origin);
        for entry in held {
            let here = section == Some(*entry);
            if chips::menu_row(ui, entry.label(), here) && !here {
                choice = Some(Choice::Go((*entry).clone()));
            }
        }
        if origin == &Origin::Plex
            && rooms > 0
            && chips::menu_row(ui, &format!("Watch together · {rooms}"), false)
        {
            choice = Some(Choice::Rooms(slot.rect));
        }
    });
    let rect = slot.rect;
    paint_face(ui, &slot.response, rect, lit || open);
    if lit {
        crate::ui::tenfoot::prefer(&slot.response);
    }
    let mark = marks::source_width(origin, 10.0);
    marks::paint_source(
        ui.painter(),
        origin,
        rect.center().x - mark / 2.0,
        rect.center().y,
        10.0,
    );
    choice
}

/// One icon button of the compact strip, lit when `selected`, its `tip` its
/// name for the pointer and for a screen reader.
fn icon_button(ui: &mut Ui, glyph: Icon, selected: bool, tip: &str) -> egui::Response {
    let response = ui
        .allocate_response(vec2(ICON_BUTTON, ICON_BUTTON), Sense::click())
        .on_hover_text(tip);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip));
    let response = crate::ui::cards::pointer(response);
    icon_face(ui, &response, glyph, selected);
    if selected {
        crate::ui::tenfoot::prefer(&response);
    }
    response
}

/// A strip button's wash, icon and focus ring.
fn icon_face(ui: &Ui, response: &egui::Response, glyph: Icon, selected: bool) {
    let rect = response.rect;
    paint_face(ui, response, rect, selected);
    let ink = if selected {
        theme::palette().accent
    } else {
        theme::palette().nav
    };
    icon::paint(ui.painter(), glyph, Size::Regular, rect.center(), ink);
}

/// The wash under a strip button and its focus ring.
fn paint_face(ui: &Ui, response: &egui::Response, rect: Rect, selected: bool) {
    let fill = if selected {
        theme::palette().wash(SELECTED)
    } else if response.hovered() {
        theme::palette().wash(HOVER)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme::CARD_RADIUS, fill);
    controls::ring_when_focused(ui.painter(), response, rect, RADIUS);
}

/// The source switcher: one row naming the server in front, which opens the
/// list of every source grouped by kind. A Plex server in the list connects to
/// it, a Jellyfin server shows its first library, and the last two rows lead to
/// the Sources screen.
fn switch_row(ui: &mut Ui, switcher: &Switcher<'_>) -> Option<Choice> {
    let response = ui
        .allocate_response(vec2(ui.available_width(), ROW_HEIGHT), Sense::click())
        .on_hover_text("Servers and accounts");
    let slot = chips::Slot {
        rect: response.rect,
        response: crate::ui::cards::pointer(response),
    };
    let mut choice = None;
    let rect = slot.rect;
    let open = chips::menu(&slot, |ui| {
        // The list is as wide as the row it hangs from, not as the window.
        ui.set_width(rect.width() - 8.0);
        choice = switcher_menu(ui, switcher);
    });
    let fill = theme::palette().wash(if open {
        SELECTED
    } else if slot.response.hovered() {
        HOVER
    } else {
        10
    });
    ui.painter().rect_filled(rect, theme::CARD_RADIUS, fill);
    ui.painter().rect_stroke(
        rect,
        theme::CARD_RADIUS,
        egui::Stroke::new(theme::HAIRLINE, theme::palette().rule()),
        egui::StrokeKind::Inside,
    );
    let left = rect.min.x + INSET;
    let mark = match switcher.front() {
        Some(origin) => marks::paint_source(ui.painter(), &origin, left, rect.center().y, 10.0),
        // Several sources: a plain dot rather than one service's mark.
        None => {
            ui.painter().circle_filled(
                pos2(left + 4.0, rect.center().y),
                4.0,
                theme::palette().accent,
            );
            8.0
        }
    };
    let label = Rect::from_min_max(rect.min, pos2(rect.max.x - 26.0, rect.max.y));
    draw_label(
        ui,
        label,
        left + mark + 8.0,
        switcher.label(),
        theme::medium(14.0),
        theme::palette().text,
    );
    controls::ring_when_focused(ui.painter(), &slot.response, rect, RADIUS);
    // The chevron that says the row opens a list.
    icon::paint(
        ui.painter(),
        Icon::ChevronDown,
        Size::Regular,
        pos2(rect.max.x - 6.0 - icon::SIZE / 2.0, rect.center().y),
        theme::palette().muted,
    );
    choice
}

/// The switcher's list: Plex servers, then Jellyfin servers, then the two rows
/// that manage them.
fn switcher_menu(ui: &mut Ui, switcher: &Switcher<'_>) -> Option<Choice> {
    let mut choice = None;
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    if !switcher.plex.is_empty() || !switcher.connected.is_empty() {
        menu_caption(ui, &Origin::Plex);
        if switcher.plex.is_empty() {
            // The account has not listed its servers yet: the connected one
            // is still shown as where the app is.
            chips::menu_row(ui, switcher.connected, true);
        }
        for (index, name) in switcher.plex.iter().enumerate() {
            let here = name == switcher.connected;
            if chips::menu_row(ui, name, here) && !here {
                choice = Some(Choice::Connect(index));
            }
        }
    }
    if !switcher.jellyfin.is_empty() {
        menu_caption(ui, &Origin::Jellyfin(String::new()));
        for server in switcher.jellyfin {
            let label = if server.answering {
                server.name.clone()
            } else {
                format!("{} (not answering)", server.name)
            };
            if chips::menu_row(ui, &label, false) && server.answering {
                choice = Some(Choice::Server(server.id.clone()));
            }
        }
    }
    ui.add_space(4.0);
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    ui.painter().hline(
        rule.x_range(),
        rule.center().y,
        egui::Stroke::new(1.0, theme::palette().rule()),
    );
    if chips::menu_row(ui, "Manage sources", false) {
        choice = Some(Choice::Go(Entry::Sources));
    }
    if chips::menu_row(ui, "+ Add a source", false) {
        choice = Some(Choice::AddSource);
    }
    choice
}

/// A service's mark over its servers in the switcher's list. The Plex wordmark
/// names itself; the Jellyfin icon is followed by its name.
fn menu_caption(ui: &mut Ui, origin: &Origin) {
    let width = ui
        .available_width()
        .max(chips::MENU_WIDTH + chips::CHECK_COLUMN);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let left = rect.min.x + theme::SPACING_BASE;
    let y = rect.max.y - 10.0;
    let mark = marks::paint_source(ui.painter(), origin, left, y, 9.0);
    if origin.is_jellyfin() {
        ui.painter().text(
            pos2(left + mark + 6.0, y),
            Align2::LEFT_CENTER,
            origin.label().to_uppercase(),
            theme::semibold(11.0),
            theme::palette().muted,
        );
    }
}

/// The search field: a rounded well with a magnifier, its own text being
/// [`Field::query`]. Answers with the trimmed query when it differs from
/// [`Field::reported`] or when Enter committed it, and clears [`Field::focus`]
/// once the focus has been asked for.
///
/// The comparison cannot read [`Field::query`] back as it was: egui writes this
/// frame's keystrokes into that shared `String` while drawing the field
/// (`text_edit::builder::events` takes `&mut dyn TextBuffer`), so a trimmed
/// query differs from the text it was trimmed from whenever the field holds
/// leading or trailing whitespace. Only a change from [`Field::reported`] asks
/// for anything; the Search screen's own debounce decides when the query is
/// asked for.
fn search_field(ui: &mut Ui, field: &mut Field<'_>, selected: bool) -> Option<(String, bool)> {
    let last = field.reported.clone();
    let answer = controls::Field::new(field.query, SEARCH_HINT, "rail-search")
        .leading(Icon::Search)
        .height(ROW_HEIGHT)
        .selected(selected)
        .show(ui);
    let edit = answer.response;
    if *field.focus {
        edit.request_focus();
        *field.focus = false;
    }
    // The focus reported here is what gates the screen's card selection this
    // frame and its Backspace/`/` keys in the frame after.
    field.typed |= edit.has_focus();
    let submitted = answer.submitted;
    let query = field.query.trim().to_owned();
    let changed = query != last;
    if submitted || changed {
        *field.reported = query.clone();
    }
    (submitted || changed).then_some((query, submitted))
}

/// A main navigation row: icon and label, lit when selected.
fn nav_row(ui: &mut Ui, label: &str, glyph: Icon, selected: bool) -> bool {
    let response = ui.allocate_response(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let response = crate::ui::cards::pointer(response);
    let rect = response.rect;
    let fill = if selected {
        theme::palette().wash(SELECTED)
    } else if response.hovered() {
        theme::palette().wash(HOVER)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme::CARD_RADIUS, fill);
    let (ink, text) = if selected {
        (theme::palette().accent, theme::palette().text)
    } else {
        (theme::palette().nav, theme::palette().nav)
    };
    icon::paint(
        ui.painter(),
        glyph,
        Size::Regular,
        pos2(rect.min.x + INSET + icon::SIZE / 2.0, rect.center().y),
        ink,
    );
    let left = rect.min.x + INSET + 30.0;
    draw_label(ui, rect, left, label, theme::medium(14.5), text);
    controls::ring_when_focused(ui.painter(), &response, rect, RADIUS);
    if selected {
        crate::ui::tenfoot::prefer(&response);
    }
    response.clicked()
}

/// A library row under its server's caption.
fn sub_row(ui: &mut Ui, label: &str, selected: bool) -> bool {
    sub_response(ui, label, selected).clicked()
}

/// A row drawn as a library row is, answering its response.
fn sub_response(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let response = ui.allocate_response(vec2(ui.available_width(), SUB_HEIGHT), Sense::click());
    let response = crate::ui::cards::pointer(response);
    let rect = response.rect;
    let fill = if selected {
        theme::palette().wash(SELECTED)
    } else if response.hovered() {
        theme::palette().wash(HOVER)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme::CARD_RADIUS, fill);
    if selected {
        ui.painter().circle_filled(
            pos2(rect.min.x + INSET - 4.0, rect.center().y),
            2.5,
            theme::palette().accent,
        );
    }
    let color = if selected {
        theme::palette().text
    } else {
        theme::palette().nav_sub
    };
    draw_label(
        ui,
        rect,
        rect.min.x + INSET + 4.0,
        label,
        theme::body(),
        color,
    );
    controls::ring_when_focused(ui.painter(), &response, rect, RADIUS);
    if selected {
        crate::ui::tenfoot::prefer(&response);
    }
    response
}

/// The small capitals over a source's libraries: the service's mark (or a letter
/// badge where this app ships no mark for it), then the server's own name.
fn caption(ui: &mut Ui, origin: &Origin, server: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let y = rect.max.y - 10.0;
    let logo = marks::paint_source(ui.painter(), origin, rect.min.x + INSET, y, 10.0);
    let name = if server.is_empty() {
        origin.label()
    } else {
        server
    }
    .to_uppercase();
    let left = rect.min.x + INSET + logo + 8.0;
    let width = rect.max.x - left;
    let font = theme::semibold(11.0);
    let shown = elide(ui.painter(), &name, width, &font);
    ui.painter().text(
        pos2(left, y),
        Align2::LEFT_CENTER,
        shown,
        font,
        theme::palette().muted,
    );
}

/// A row that leads nowhere: what a source answered when its libraries did not
/// arrive, dimmed under that source's header.
fn note_row(ui: &mut Ui, note: &str) {
    let rect = ui
        .allocate_response(vec2(ui.available_width(), SUB_HEIGHT), Sense::hover())
        .rect;
    draw_label(
        ui,
        rect,
        rect.min.x + INSET + 4.0,
        note,
        theme::body(),
        theme::palette().muted,
    );
}

/// Draw one left-aligned, vertically centred label from `left`, ellipsising it
/// when it would run past the row.
fn draw_label(ui: &Ui, rect: Rect, left: f32, text: &str, font: FontId, color: Color32) {
    let shown = elide(ui.painter(), text, rect.max.x - left - 8.0, &font);
    ui.painter().text(
        pos2(left, rect.center().y),
        Align2::LEFT_CENTER,
        shown,
        font,
        color,
    );
}

/// `text`, cut to fit `width` with a trailing `…`.
///
/// The whole label is measured once; the cut point is binary searched only
/// when it does not fit, so a rail row costs one text layout per frame in the
/// usual case.
pub(crate) fn elide(painter: &egui::Painter, text: &str, width: f32, font: &FontId) -> String {
    let measure = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    if width <= 0.0 {
        return String::new();
    }
    if measure(text) <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let fits = |len: usize| {
        let prefix: String = chars.iter().take(len).collect();
        measure(&format!("{prefix}…")) <= width
    };
    let mut lo = 0usize;
    let mut hi = chars.len();
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let kept: String = chars.iter().take(lo).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(origin: Origin, server: &str, id: &str, title: &str) -> Library {
        Library {
            origin,
            server: server.to_owned(),
            id: id.to_owned(),
            title: title.to_owned(),
        }
    }

    /// Two Plex sections on the connected server, then one library on each of two
    /// Jellyfin servers — the shape both sources arrive in.
    fn libraries() -> Vec<Library> {
        vec![
            library(Origin::Plex, "NAS", "11", "Movies"),
            library(Origin::Plex, "NAS", "12", "TV Shows"),
            library(
                Origin::Jellyfin("a5".to_owned()),
                "Aurora",
                &crate::source::jellyfin_id("a5", "lib1"),
                "Films",
            ),
            library(
                Origin::Jellyfin("b7".to_owned()),
                "Basalt",
                &crate::source::jellyfin_id("b7", "lib2"),
                "Shows",
            ),
        ]
    }

    #[test]
    fn rail_entries_follow_home_then_libraries_then_settings() {
        let built = entries(&libraries());
        let labels: Vec<&str> = built.iter().map(Entry::label).collect();
        assert_eq!(
            labels,
            ["Home", "Movies", "TV Shows", "Films", "Shows", "Settings"]
        );
        assert_eq!(
            built.get(1),
            Some(&Entry::Section {
                id: "11".to_owned(),
                title: "Movies".to_owned()
            })
        );
    }

    #[test]
    fn rail_keeps_home_and_settings_without_libraries() {
        let built = entries(&[]);
        assert_eq!(
            built.iter().map(Entry::label).collect::<Vec<_>>(),
            ["Home", "Settings"]
        );
    }

    /// One header per server: the two Plex sections share one, and the two
    /// Jellyfin servers each get their own — a library is never listed under a
    /// server that does not hold it.
    #[test]
    fn each_server_gets_one_header_over_its_own_libraries() {
        let grouped = headers(&libraries());
        let named: Vec<(&str, &str)> = grouped
            .iter()
            .map(|(_, origin, server)| (origin.label(), server.as_str()))
            .collect();
        assert_eq!(
            named,
            [
                ("Plex", "NAS"),
                ("Jellyfin", "Aurora"),
                ("Jellyfin", "Basalt")
            ]
        );
        assert_eq!(
            grouped
                .iter()
                .map(|(index, _, _)| *index)
                .collect::<Vec<_>>(),
            [0, 2, 3]
        );
        // With nothing listed there is nothing to head.
        assert!(headers(&[]).is_empty());
    }

    /// Two libraries of the same title, from two sources, are still two rows: the
    /// rail lights one row by id, and a Jellyfin id cannot be a Plex section key.
    #[test]
    fn a_library_row_is_told_apart_by_its_source_not_its_title() {
        let rows = vec![
            library(Origin::Plex, "NAS", "11", "Movies"),
            library(
                Origin::Jellyfin("a5".to_owned()),
                "Aurora",
                &crate::source::jellyfin_id("a5", "lib1"),
                "Movies",
            ),
        ];
        let built = entries(&rows);
        let ids: Vec<&str> = built
            .iter()
            .filter_map(|e| match e {
                Entry::Section { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(
            ids.first().copied().unwrap_or_default(),
            ids.get(1).copied().unwrap_or_default()
        );
        assert_eq!(headers(&rows).len(), 2);
    }

    /// Search is the rail's field, not one of its rows: a rail entry the user
    /// could click would be a second way to the same screen.
    fn held(name: &str) -> SwitcherServer {
        SwitcherServer {
            id: name.to_lowercase(),
            name: name.to_owned(),
            answering: true,
        }
    }

    #[test]
    fn the_switcher_names_the_one_server_in_front_or_says_there_are_several() {
        let label = |connected: &str, jellyfin: &[SwitcherServer]| {
            Switcher {
                plex: &[],
                connected,
                jellyfin,
            }
            .label()
            .to_owned()
        };
        assert_eq!(label("Attic", &[]), "Attic");
        assert_eq!(label("", &[held("Loft")]), "Loft");
        assert_eq!(label("Attic", &[held("Loft")]), ALL_SOURCES);
        assert_eq!(label("", &[held("Loft"), held("Barn")]), ALL_SOURCES);
        assert_eq!(label("", &[]), ALL_SOURCES);
    }

    #[test]
    fn the_switcher_carries_a_mark_only_for_one_server_in_front() {
        let front = |connected: &str, jellyfin: &[SwitcherServer]| {
            Switcher {
                plex: &[],
                connected,
                jellyfin,
            }
            .front()
        };
        assert_eq!(front("Attic", &[]), Some(Origin::Plex));
        assert_eq!(
            front("", &[held("Loft")]),
            Some(Origin::Jellyfin("loft".to_owned()))
        );
        assert_eq!(front("Attic", &[held("Loft")]), None);
    }

    #[test]
    fn search_is_no_rail_entry() {
        assert!(!entries(&libraries()).contains(&Entry::Search));
    }

    #[test]
    fn a_section_is_selected_by_its_id_not_its_title() {
        let rows = libraries();
        let built = entries(rows.get(..2).unwrap_or_default());
        let current = Entry::Section {
            id: "12".to_owned(),
            title: "TV Shows".to_owned(),
        };
        assert_eq!(built.iter().filter(|e| *e == &current).count(), 1);
        assert_ne!(
            Entry::Section {
                id: "12".to_owned(),
                title: "Other".to_owned()
            },
            Entry::Section {
                id: "13".to_owned(),
                title: "TV Shows".to_owned()
            }
        );
    }
}
