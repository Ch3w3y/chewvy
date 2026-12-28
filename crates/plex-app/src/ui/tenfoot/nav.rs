//! The rules of directional navigation, as pure functions of rectangles.
//!
//! Nothing here knows egui's memory or a window: a frame's focusable
//! controls are a list of [`Item`]s, the hints a screen gave about them are
//! [`Group`]s, and [`step`] answers where one press of a direction takes the
//! focus. Kept apart from the engine so every rule a remote relies on (which
//! card is "down", what an edge does, where a shelf was left) has a test
//! that needs no window.

use std::collections::HashMap;

use egui::{Id, Rect};

/// A direction on a D-pad or the arrow keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    /// Whether the direction runs along the horizontal axis.
    #[must_use]
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// Whether the direction points towards larger coordinates.
    #[must_use]
    fn forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

/// How the arrows move inside a group of controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    /// By position alone, as between controls in no group.
    #[default]
    Free,
    /// A row: Left and Right step to the neighbour, in the order drawn.
    Row,
    /// A column: Up and Down step to the neighbour, in the order drawn.
    Column,
    /// The screen moves its own selection (a virtualised grid knows rows
    /// that are not laid out); the engine only handles the way out.
    Delegated,
}

/// What a screen says about a set of controls it draws together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// How the arrows move inside it.
    pub flow: Flow,
    /// The ends of its flow axis are walls: an arrow past the first or the
    /// last control stays put instead of leaving the group.
    pub sealed: bool,
    /// Arriving from outside lands on the control last focused here, not on
    /// the nearest one: a shelf keeps its column.
    pub memory: bool,
    /// While any of its controls is drawn the focus stays inside: a menu or
    /// a dialog.
    pub trap: bool,
    /// Pointer affordances (a shelf's pager arrows, a carousel's dots): the
    /// arrows never land on them, since the keys already do what they do.
    /// Tab still reaches them.
    pub pointer_only: bool,
    /// Navigation chrome (the rail) rather than page content: it is not what
    /// a page remembers as its focus, and leaving it returns to the page's
    /// own remembered control.
    pub chrome: bool,
}

impl Group {
    /// A row of controls stepped through with Left and Right.
    #[must_use]
    pub fn row() -> Self {
        Self {
            flow: Flow::Row,
            ..Self::default()
        }
    }

    /// A column of controls stepped through with Up and Down.
    #[must_use]
    pub fn column() -> Self {
        Self {
            flow: Flow::Column,
            ..Self::default()
        }
    }

    /// Controls whose screen moves its own selection among them.
    #[must_use]
    pub fn delegated() -> Self {
        Self {
            flow: Flow::Delegated,
            ..Self::default()
        }
    }

    /// Controls only the pointer needs; see [`Group::pointer_only`].
    #[must_use]
    pub fn pointer_only() -> Self {
        Self {
            pointer_only: true,
            ..Self::default()
        }
    }

    /// See [`Group::sealed`].
    #[must_use]
    pub fn sealed(mut self) -> Self {
        self.sealed = true;
        self
    }

    /// See [`Group::memory`].
    #[must_use]
    pub fn remembering(mut self) -> Self {
        self.memory = true;
        self
    }

    /// See [`Group::trap`].
    #[must_use]
    pub fn trapping(mut self) -> Self {
        self.trap = true;
        self
    }

    /// See [`Group::chrome`].
    #[must_use]
    pub fn chrome(mut self) -> Self {
        self.chrome = true;
        self
    }
}

/// One focusable control as a frame drew it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    pub rect: Rect,
    /// The innermost group it was drawn in.
    pub group: Option<Id>,
    /// Drawn on a layer over the page and in no group: window buttons, a
    /// notice. Tab reaches these; the arrows do not land on them.
    pub floating: bool,
}

/// Where one press of a direction takes the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To this control.
    To(Id),
    /// Nowhere: an edge, or nothing lies that way.
    Stay,
    /// The screen that drew the focused control moves its own selection.
    Pass,
}

/// A frame's controls and what is known about them.
#[derive(Clone, Copy)]
pub struct Map<'a> {
    pub items: &'a [Item],
    pub groups: &'a HashMap<Id, Group>,
    /// The control last focused in each group.
    pub memory: &'a HashMap<Id, Id>,
    /// Where the focus returns to when it leaves navigation chrome for the
    /// page: the page's remembered control, else its default.
    pub page: Option<Id>,
}

impl Map<'_> {
    fn item(&self, id: Id) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    fn group(&self, item: &Item) -> Group {
        item.group
            .and_then(|key| self.groups.get(&key).copied())
            .unwrap_or_default()
    }

    /// The group the focus is trapped in this frame, if a menu or a dialog
    /// is drawn: the last one drawn, which is the one on top.
    #[must_use]
    pub fn trap(&self) -> Option<Id> {
        self.items.iter().rev().find_map(|item| {
            let key = item.group?;
            self.groups.get(&key).filter(|g| g.trap).map(|_| key)
        })
    }

    /// The control a trap gives the focus to when it opens: the one
    /// remembered there, else its first.
    #[must_use]
    pub fn trap_entry(&self, trap: Id) -> Option<Id> {
        let mut inside = self.items.iter().filter(|item| item.group == Some(trap));
        let remembered = self.memory.get(&trap).copied();
        match remembered.filter(|id| self.item(*id).is_some_and(|i| i.group == Some(trap))) {
            Some(id) => Some(id),
            None => inside.next().map(|item| item.id),
        }
    }

    /// Whether `id` is drawn inside the group `key`.
    #[must_use]
    pub fn within(&self, id: Id, key: Id) -> bool {
        self.item(id).is_some_and(|item| item.group == Some(key))
    }

    /// The first control of the page itself: in no chrome, on no floating
    /// layer; the topmost, then the leftmost. What takes the focus on a
    /// screen that named no default.
    #[must_use]
    pub fn first_of_page(&self) -> Option<Id> {
        self.items
            .iter()
            .filter(|item| !item.floating && !self.group(item).chrome && !self.group(item).trap)
            .min_by(|a, b| {
                (a.rect.top(), a.rect.left())
                    .partial_cmp(&(b.rect.top(), b.rect.left()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|item| item.id)
    }
}

/// Where `dir` takes the focus from `current`.
///
/// Inside a row or a column the arrows along its axis step to the neighbour
/// in the order drawn, which holds for cards a shelf has scrolled out of
/// view. Across the axis, and from a control in no group, the nearest control
/// that way is chosen by [`nearest`]; arriving in a group that remembers
/// lands on the control last focused there.
#[must_use]
pub fn step(map: &Map<'_>, current: Id, dir: Dir) -> Step {
    let Some(from) = map.item(current) else {
        return Step::Stay;
    };
    let group = map.group(from);
    if group.flow == Flow::Delegated {
        return Step::Pass;
    }
    let along = match group.flow {
        Flow::Row => dir.horizontal(),
        Flow::Column => !dir.horizontal(),
        Flow::Free | Flow::Delegated => false,
    };
    if along {
        if let Some(next) = neighbour(map, from, dir) {
            return Step::To(next);
        }
        // A row's far end is a wall: Right at the last card stays, so a
        // held key cannot fall off a shelf into whatever is beside it.
        if group.sealed || group.trap || (group.flow == Flow::Row && dir == Dir::Right) {
            return Step::Stay;
        }
    }
    leave(map, from, dir)
}

/// Where `dir` takes the focus when the screen that owns `current` says its
/// own selection has nowhere further to go that way: out of its group.
#[must_use]
pub fn exit(map: &Map<'_>, current: Id, dir: Dir) -> Step {
    match map.item(current) {
        Some(from) => leave(map, from, dir),
        None => Step::Stay,
    }
}

/// The nearest control outside `from`'s own group, with the arrival rules.
fn leave(map: &Map<'_>, from: &Item, dir: Dir) -> Step {
    let group = map.group(from);
    if group.trap {
        // A trap's controls only see each other.
        let inside = map
            .items
            .iter()
            .filter(|item| item.group == from.group && item.id != from.id);
        return nearest(inside, from.rect, dir).map_or(Step::Stay, Step::To);
    }
    let own = from.group.filter(|_| group.flow != Flow::Free);
    let candidates = map.items.iter().filter(|item| {
        let theirs = map.group(item);
        // The rail is beside the page, never above or below it: a column of
        // chrome is entered sideways only, so Up from a page's top row does
        // not land on whichever rail row happens to be higher.
        let beside = match theirs.flow {
            Flow::Column => dir.horizontal(),
            Flow::Row => !dir.horizontal(),
            Flow::Free | Flow::Delegated => true,
        };
        item.id != from.id
            && !item.floating
            && (own.is_none() || item.group != own)
            && !theirs.trap
            && (!theirs.chrome || beside)
    });
    let Some(found) = nearest(candidates, from.rect, dir) else {
        return Step::Stay;
    };
    // Out of the rail, the page is entered where it was left.
    if group.chrome {
        if let Some(page) = map.page.filter(|id| map.item(*id).is_some()) {
            return Step::To(page);
        }
    }
    Step::To(arrival(map, found))
}

/// The control the focus lands on when the nearest one is `found`: the one
/// its group remembers, while that is still drawn.
fn arrival(map: &Map<'_>, found: Id) -> Id {
    let Some(item) = map.item(found) else {
        return found;
    };
    let Some(key) = item.group else {
        return found;
    };
    if !map.group(item).memory {
        return found;
    }
    map.memory
        .get(&key)
        .copied()
        .filter(|id| map.within(*id, key))
        .unwrap_or(found)
}

/// The next control along a row or a column, in the order drawn.
fn neighbour(map: &Map<'_>, from: &Item, dir: Dir) -> Option<Id> {
    let members: Vec<&Item> = map
        .items
        .iter()
        .filter(|item| item.group == from.group)
        .collect();
    let at = members.iter().position(|item| item.id == from.id)?;
    let next = if dir.forward() {
        at.checked_add(1)?
    } else {
        at.checked_sub(1)?
    };
    members.get(next).map(|item| item.id)
}

/// The first or the last control of `current`'s row or column (Home, End),
/// or the one `pages` controls on (PageUp, PageDown, negative for up). `None`
/// outside a row or a column, where those keys keep their usual meaning.
#[must_use]
pub fn jump(map: &Map<'_>, current: Id, to: Jump) -> Option<Id> {
    let from = map.item(current)?;
    if !matches!(map.group(from).flow, Flow::Row | Flow::Column) {
        return None;
    }
    let members: Vec<&Item> = map
        .items
        .iter()
        .filter(|item| item.group == from.group)
        .collect();
    let at = members.iter().position(|item| item.id == from.id)?;
    let last = members.len().checked_sub(1)?;
    let index = match to {
        Jump::First => 0,
        Jump::Last => last,
        Jump::By(by) => {
            let moved = i64::try_from(at).ok()?.saturating_add(i64::from(by));
            usize::try_from(moved.max(0)).ok()?.min(last)
        }
    };
    members
        .get(index)
        .map(|item| item.id)
        .filter(|id| *id != current)
}

/// Where Home, End, PageUp and PageDown go in a row or a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    First,
    Last,
    /// This many controls on (negative: back).
    By(i32),
}

/// How much a sideways offset counts against distance along the direction
/// pressed: a control straight ahead wins over a nearer one off to a side.
const ACROSS_WEIGHT: f32 = 3.0;

/// The control among `candidates` that `dir` reaches from `from`.
///
/// A candidate counts only if it lies beyond `from` that way (its centre
/// past `from`'s centre and its near edge past `from`'s middle). Among
/// those, the score is the gap along the direction plus [`ACROSS_WEIGHT`]
/// times the gap across it, and controls that overlap `from` across the
/// direction (the same row for Left and Right, the same column for Up and
/// Down) have no gap across at all. No cone cuts candidates off: Left from a
/// shelf's first card must reach the rail however far up its rows are.
#[must_use]
pub fn nearest<'a>(candidates: impl Iterator<Item = &'a Item>, from: Rect, dir: Dir) -> Option<Id> {
    let mut best: Option<(f32, Id)> = None;
    for item in candidates {
        let Some(score) = score(from, item.rect, dir) else {
            continue;
        };
        if best.is_none_or(|(least, _)| score < least) {
            best = Some((score, item.id));
        }
    }
    best.map(|(_, id)| id)
}

fn score(from: Rect, to: Rect, dir: Dir) -> Option<f32> {
    if !from.is_finite() || !to.is_finite() {
        return None;
    }
    // Lay both out as if the direction were Right: `a` runs along it.
    let (from_a, from_b, to_a, to_b) = if dir.horizontal() {
        (from.x_range(), from.y_range(), to.x_range(), to.y_range())
    } else {
        (from.y_range(), from.x_range(), to.y_range(), to.x_range())
    };
    let (ahead, gap) = if dir.forward() {
        (
            to_a.center() > from_a.center() && to_a.min >= from_a.center(),
            to_a.min - from_a.max,
        )
    } else {
        (
            to_a.center() < from_a.center() && to_a.max <= from_a.center(),
            from_a.min - to_a.max,
        )
    };
    if !ahead {
        return None;
    }
    let across = if to_b.max < from_b.min {
        from_b.min - to_b.max
    } else if to_b.min > from_b.max {
        to_b.min - from_b.max
    } else {
        0.0
    };
    // Among controls level with each other the one whose near corner is
    // closest wins, so Down from a wide button lands under its left end.
    let lean = (to_b.min - from_b.min).abs() * 0.001;
    Some(gap.max(0.0) + ACROSS_WEIGHT * across + lean)
}

/// The scroll offset that brings `top..bottom` (in a list's own content
/// coordinates) `margin` clear of a viewport `viewport` tall scrolled to
/// `offset`, or `None` when it already is. The least movement that shows it:
/// a row below the fold arrives at the bottom, one above at the top.
#[must_use]
pub fn reveal_offset(
    offset: f32,
    viewport: f32,
    top: f32,
    bottom: f32,
    margin: f32,
) -> Option<f32> {
    if !(offset.is_finite() && viewport.is_finite() && top.is_finite() && bottom.is_finite()) {
        return None;
    }
    // A row taller than the room shows its top.
    let margin = margin.clamp(0.0, ((viewport - (bottom - top)) / 2.0).max(0.0));
    if top - margin < offset {
        Some((top - margin).max(0.0))
    } else if bottom + margin > offset + viewport {
        Some((bottom + margin - viewport).max(0.0))
    } else {
        None
    }
}

/// What takes the focus when a screen opens or is returned to.
///
/// `remembered` is the control the screen had when it was left and `default`
/// the one it names as its main action; each counts only while drawn. A
/// screen that is still loading has drawn neither, and the answer is `None`
/// until it has: the default's arrival is what says the page is there, so a
/// remembered control that is gone (a poster on a page not read again) gives
/// way to it at once. `fallback` is the page's first control, taken only once
/// the screen has `settled` without naming a default.
#[must_use]
pub fn restore(
    remembered: Option<Id>,
    default: Option<Id>,
    fallback: Option<Id>,
    settled: bool,
) -> Option<Id> {
    remembered.or(default).or(fallback.filter(|_| settled))
}

/// The most screens whose focus is remembered; the oldest are forgotten.
const SCREENS: usize = 64;

/// The control each screen last had the focus on, so Back lands where the
/// user left. Keyed by the history entry (a library, one title's page).
#[derive(Clone, Debug, Default)]
pub struct Screens {
    /// Oldest first.
    seen: Vec<(u64, Id)>,
}

impl Screens {
    /// Remember that `screen`'s focus is on `id`.
    pub fn remember(&mut self, screen: u64, id: Id) {
        if self.seen.last() == Some(&(screen, id)) {
            return;
        }
        self.seen.retain(|(key, _)| *key != screen);
        self.seen.push((screen, id));
        if self.seen.len() > SCREENS {
            self.seen.remove(0);
        }
    }

    /// The control `screen` last had the focus on.
    #[must_use]
    pub fn get(&self, screen: u64) -> Option<Id> {
        self.seen
            .iter()
            .find(|(key, _)| *key == screen)
            .map(|(_, id)| *id)
    }
}

/// What Back (Escape, Backspace, a remote's Back) does in the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerBack {
    /// Close the open menu.
    CloseMenu,
    /// Close the playback information sheet.
    CloseInfo,
    /// Give the arrows back to seeking and let the controls fade.
    HideControls,
    /// Leave full screen, staying in the player.
    LeaveFullscreen,
    /// Leave the player.
    Leave,
}

/// One Back press in the player: the innermost thing open closes first.
///
/// At a desk Escape leaves full screen before it leaves the player, as every
/// desktop player does. A ten-foot layout is full screen by design, so there
/// Back never drops out of it: it lets go of the controls if the focus is on
/// one, then leaves the player.
#[must_use]
pub fn player_back(
    menu: bool,
    info: bool,
    on_controls: bool,
    fullscreen: bool,
    ten_foot: bool,
) -> PlayerBack {
    if menu {
        PlayerBack::CloseMenu
    } else if info {
        PlayerBack::CloseInfo
    } else if ten_foot && on_controls {
        PlayerBack::HideControls
    } else if fullscreen && !ten_foot {
        PlayerBack::LeaveFullscreen
    } else {
        PlayerBack::Leave
    }
}

/// What an arrow does in the player of a ten-foot layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerArrow {
    /// Seek by this many seconds.
    Seek(f64),
    /// Show the controls with the focus on Play/Pause.
    ShowControls,
    /// The focus is on a control: the arrow moves it.
    Navigate,
}

/// See [`PlayerArrow`]: with the focus on no control Left and Right seek and
/// Up and Down bring the controls up; with it on one, the arrows are the
/// focus's.
#[must_use]
pub fn player_arrow(dir: Dir, on_controls: bool) -> PlayerArrow {
    if on_controls {
        return PlayerArrow::Navigate;
    }
    match dir {
        Dir::Left => PlayerArrow::Seek(-10.0),
        Dir::Right => PlayerArrow::Seek(10.0),
        Dir::Up | Dir::Down => PlayerArrow::ShowControls,
    }
}
