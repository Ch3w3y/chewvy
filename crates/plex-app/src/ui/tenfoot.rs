//! The focus engine: navigation by D-pad or arrow keys.
//!
//! A television has no pointer. Everything is reached by four directions,
//! Enter and Back, so one control always holds the focus, the focus is
//! always in view, and each direction goes where the eye expects. egui moves
//! its focus with the arrows by itself, but only from a control that already
//! has it, with no memory, no edges and no knowledge of rows a list has not
//! laid out. This module is the layer that supplies those.
//!
//! # How it works
//!
//! Every focusable control already calls the focus ring's functions each
//! frame ([`controls::ring_when_focused`] and its siblings). Those calls
//! [`register`] the control here, so the engine holds the frame's focusable
//! rectangles without any screen listing them. A screen adds hints where
//! position alone is not enough: [`enter`]/[`leave`] bracket a
//! [`Group`] (a shelf is a row that remembers its column, the rail is a
//! column whose ends are walls, a menu is a trap), [`default_focus`] names
//! the control that takes the focus when the screen opens, and [`screen`]
//! says which history entry is on screen so each remembers its own focus.
//!
//! At the first registration of a frame the engine reads the keys against
//! the frame before ([`nav::step`] is the pure rule) and moves egui's own
//! focus, so Tab, a screen reader and the arrows always agree on where it is.
//!
//! # Desktop and ten-foot
//!
//! The arrows navigate at both densities. What only
//! [`Density::TenFoot`] adds: the focus is never left on nothing (a screen's
//! default takes it), Escape on a top-level screen moves it to the rail, and
//! the ring is drawn to be found from across a room. At a desk a screen's
//! default takes the focus only when the screen was opened from the keyboard.
//!
//! [`controls::ring_when_focused`]: crate::ui::controls::ring_when_focused

pub mod nav;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use egui::{Context, Id, Key, Rect, Response};

pub use nav::{Dir, Group};

use crate::ui::theme::layout::{self, Density};

/// How far inside its scroll area's edges a newly focused control is
/// brought, at a desk and in a ten-foot layout.
const REVEAL: [f32; 2] = [16.0, 40.0];
/// How long a screen that names no default is given before its first
/// control takes the focus, in seconds: long enough for a page that does
/// name one to have drawn it.
const SETTLE: f64 = 0.25;
/// How long the engine waits for a screen to draw anything focusable before
/// it stops trying to place the focus there, in seconds.
const GIVE_UP: f64 = 20.0;
/// How many controls PageUp and PageDown move in a column.
const PAGE: i32 = 5;

/// Which arrows a focused control keeps for itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// Left and Right: a slider, a seek bar.
    Horizontal,
}

/// One frame's focusable controls and what its screens said about them.
#[derive(Clone, Debug, Default)]
struct Frame {
    pass: u64,
    screen: Option<u64>,
    /// The screen places the focus itself (the player): no default is taken.
    manual: bool,
    items: Vec<nav::Item>,
    groups: HashMap<Id, Group>,
    default: Option<Id>,
    claims: HashMap<Id, Claim>,
}

/// A screen was opened and its focus is still to be placed.
#[derive(Clone, Copy, Debug)]
struct Pending {
    since: f64,
    /// The page's first control took the focus because nothing better had
    /// been drawn yet; the default still takes over if it arrives while the
    /// focus has not moved.
    fallback: Option<Id>,
}

#[derive(Clone, Debug, Default)]
struct State {
    prev: Frame,
    cur: Frame,
    /// The pass the engine last started in.
    started: Option<u64>,
    /// The groups being drawn, innermost last.
    stack: Vec<Id>,
    /// The control last focused in each group.
    memory: HashMap<Id, Id>,
    screens: nav::Screens,
    /// The screen of the frame before `prev`.
    last_screen: Option<u64>,
    pending: Option<Pending>,
    /// The focus the frame before had, which Escape has cleared by the time
    /// this frame reads it.
    last_focus: Option<Id>,
    /// Where the focus was when a trap took it, to give it back.
    return_to: Option<Id>,
    /// The last input was a key, not the pointer.
    keyboard: bool,
    /// The control the engine moved the focus to, until it is scrolled to.
    reveal: Option<Id>,
    /// A direction a screen's own selection could not go, to be taken as a
    /// way out of its group at the next frame.
    exit: Option<(Id, Dir)>,
}

fn state_id() -> Id {
    Id::new("chewvy-tenfoot-engine")
}

fn with<R>(ctx: &Context, f: impl FnOnce(&mut State) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(state_id())))
}

/// Whether the window is drawn for a television this frame.
#[must_use]
pub fn active(ctx: &Context) -> bool {
    layout::density(ctx) == Density::TenFoot
}

/// `natural` raised to the smallest box a control is given at this window's
/// density. At a desk every control already clears the pointer's minimum, so
/// this changes nothing there.
#[must_use]
pub fn target(ctx: &Context, natural: f32) -> f32 {
    match layout::density(ctx) {
        Density::Desktop => natural,
        Density::TenFoot => natural.max(Density::TenFoot.min_target()),
    }
}

/// Start the engine's frame: read the keys against the controls the last
/// frame drew. Runs once a frame, at the first call; every other entry point
/// calls it, so a screen only needs it when it draws nothing focusable but
/// still wants the keys read (the player with its controls hidden).
pub fn begin(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    let fresh = with(ctx, |state| {
        if state.started == Some(pass) {
            return false;
        }
        state.started = Some(pass);
        state.last_screen = state.prev.screen;
        state.prev = std::mem::take(&mut state.cur);
        state.cur.pass = pass;
        state.stack.clear();
        true
    });
    if fresh {
        drive(ctx);
    }
}

/// The keys this frame pressed that the engine answers.
struct Keys {
    arrow: Option<Dir>,
    jump: Option<nav::Jump>,
    escape: bool,
    any_key: bool,
    pointer: bool,
    time: f64,
}

fn read_keys(ctx: &Context) -> Keys {
    ctx.input(|i| {
        let plain = !i.modifiers.any();
        let pressed = |key| plain && i.key_pressed(key);
        let arrow = if pressed(Key::ArrowLeft) {
            Some(Dir::Left)
        } else if pressed(Key::ArrowRight) {
            Some(Dir::Right)
        } else if pressed(Key::ArrowUp) {
            Some(Dir::Up)
        } else if pressed(Key::ArrowDown) {
            Some(Dir::Down)
        } else {
            None
        };
        let jump = if pressed(Key::Home) {
            Some(nav::Jump::First)
        } else if pressed(Key::End) {
            Some(nav::Jump::Last)
        } else if pressed(Key::PageUp) {
            Some(nav::Jump::By(-PAGE))
        } else if pressed(Key::PageDown) {
            Some(nav::Jump::By(PAGE))
        } else {
            None
        };
        Keys {
            arrow,
            jump,
            escape: i.key_pressed(Key::Escape),
            any_key: i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. })),
            pointer: i.pointer.any_pressed() || i.pointer.is_moving(),
            time: i.time,
        }
    })
}

/// What the engine decided to do with egui's focus this frame.
#[derive(Default)]
struct Verdict {
    /// Give the focus to this control.
    focus: Option<Id>,
    /// egui's own arrow move is not to happen this frame.
    hold: bool,
}

fn drive(ctx: &Context) {
    let keys = read_keys(ctx);
    let focus = ctx.memory(|m| m.focused());
    let typing = ctx.text_edit_focused();
    let ten_foot = active(ctx);
    let verdict = with(ctx, |state| {
        if keys.any_key {
            state.keyboard = true;
        } else if keys.pointer {
            state.keyboard = false;
        }
        let verdict = decide(state, &keys, focus, typing, ten_foot);
        state.last_focus = verdict.focus.or(focus);
        if verdict.focus.is_some() {
            state.reveal = verdict.focus;
        }
        verdict
    });
    if with(ctx, |state| {
        state.pending.is_some_and(|p| p.fallback.is_none())
    }) {
        // A screen that is still loading draws nothing new by itself; the
        // focus is placed once it has settled.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE));
    }
    if verdict.hold || verdict.focus.is_some() {
        // egui would otherwise move the focus again, from where it was put.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    if let Some(id) = verdict.focus {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

fn decide(
    state: &mut State,
    keys: &Keys,
    focus: Option<Id>,
    typing: bool,
    ten_foot: bool,
) -> Verdict {
    let mut verdict = Verdict::default();
    let screen_changed = state.prev.screen != state.last_screen && state.prev.screen.is_some();
    let driven = ten_foot || state.keyboard;
    let exit = state.exit.take();

    // What the last frame's focus says about memory: each group its control,
    // each screen its own (chrome and menus are not a page's place).
    let registered = focus.and_then(|id| state.prev.items.iter().find(|item| item.id == id));
    if let Some(item) = registered.copied() {
        let group = item
            .group
            .and_then(|key| state.prev.groups.get(&key).copied())
            .unwrap_or_default();
        if let Some(key) = item.group.filter(|_| group.memory && !group.chrome) {
            state.memory.insert(key, item.id);
        }
        if let Some(screen) = state.prev.screen {
            if !group.chrome && !group.trap && !item.floating {
                state.screens.remember(screen, item.id);
            }
        }
    }

    let page = {
        let present = |id: &Id| state.prev.items.iter().any(|item| item.id == *id);
        state
            .prev
            .screen
            .and_then(|screen| state.screens.get(screen))
            .filter(present)
            .or(state.prev.default.filter(present))
    };
    let map = nav::Map {
        items: &state.prev.items,
        groups: &state.prev.groups,
        memory: &state.memory,
        page,
    };

    if screen_changed && !state.prev.manual {
        state.pending = driven.then_some(Pending {
            since: keys.time,
            fallback: None,
        });
        // A menu row that opened this screen: the focus belongs to the new
        // page, not back on the button whose menu it was.
        state.return_to = None;
    }

    // A menu or a dialog holds the focus while it is drawn, and gives it
    // back to whatever opened it.
    if let Some(trap) = map.trap() {
        let inside = focus.is_some_and(|id| map.within(id, trap));
        if !inside && driven {
            if state.return_to.is_none() {
                state.return_to = focus.or(state.last_focus);
            }
            verdict.focus = map.trap_entry(trap);
            return verdict;
        }
    } else if let Some(back) = state.return_to.take() {
        if map.items.iter().any(|item| item.id == back) && driven {
            verdict.focus = Some(back);
            return verdict;
        }
    }

    if keys.pointer && !ten_foot {
        state.pending = None;
    }

    if let Some((from, dir)) = exit {
        verdict.hold = true;
        if let nav::Step::To(id) = nav::exit(&map, from, dir) {
            verdict.focus = Some(id);
        }
        return verdict;
    }

    if let (Some(to), Some(current)) = (keys.jump, focus) {
        if !typing {
            if let Some(id) = nav::jump(&map, current, to) {
                verdict.focus = Some(id);
                return verdict;
            }
        }
    }

    if let Some(dir) = keys.arrow {
        state.pending = None;
        // The caret owns Left and Right in a text field.
        if typing && dir.horizontal() {
            return verdict;
        }
        match focus {
            Some(current) if registered.is_some() => {
                verdict.hold = true;
                let claimed =
                    state.prev.claims.get(&current) == Some(&Claim::Horizontal) && dir.horizontal();
                if !claimed {
                    if let nav::Step::To(id) = nav::step(&map, current, dir) {
                        verdict.focus = Some(id);
                    }
                }
            }
            // A control the engine was never told about: egui's own move.
            Some(_) => {}
            None if !state.prev.manual => {
                verdict.focus = nav::restore(page, None, map.first_of_page(), true);
            }
            None => {}
        }
        return verdict;
    }

    // A screen that opened: its remembered control, else its default.
    if let Some(pending) = state.pending {
        let waited = keys.time - pending.since;
        if let Some(fallback) = pending.fallback {
            let default = state
                .prev
                .default
                .filter(|id| map.items.iter().any(|item| item.id == *id));
            if focus != Some(fallback) || waited > GIVE_UP {
                state.pending = None;
            } else if let Some(id) = default {
                state.pending = None;
                verdict.focus = Some(id);
            }
            return verdict;
        }
        if let Some(id) = page {
            state.pending = None;
            if focus != Some(id) {
                verdict.focus = Some(id);
            }
        } else if let Some(id) = map.first_of_page().filter(|_| waited >= SETTLE) {
            state.pending = Some(Pending {
                since: pending.since,
                fallback: Some(id),
            });
            if focus != Some(id) {
                verdict.focus = Some(id);
            }
        } else if waited > GIVE_UP {
            state.pending = None;
        }
        return verdict;
    }

    // Across a room the focus is never on nothing.
    if ten_foot && focus.is_none() && !state.prev.manual {
        let rail = keys_escape_target(state, &map, keys);
        verdict.focus = rail.or_else(|| nav::restore(page, None, map.first_of_page(), true));
    }
    verdict
}

/// Where Escape leaves the focus on a screen with nowhere to go back to: on
/// the rail's row for the screen, unless the focus was already in the rail,
/// where it stays put.
fn keys_escape_target(state: &State, map: &nav::Map<'_>, keys: &Keys) -> Option<Id> {
    if !keys.escape {
        return None;
    }
    let was = state.last_focus?;
    let chrome = map
        .groups
        .iter()
        .find(|(_, group)| group.chrome)
        .map(|(key, _)| *key)?;
    if map.within(was, chrome) {
        return Some(was);
    }
    state
        .memory
        .get(&chrome)
        .copied()
        .filter(|id| map.within(*id, chrome))
}

/// Say which screen is drawn: `key` identifies the history entry (a library,
/// one title's page), so each remembers its own focus and Back lands on the
/// control it was left on.
pub fn screen(ctx: &Context, key: impl std::hash::Hash + std::fmt::Debug) {
    begin(ctx);
    let key = Id::new(key).value();
    with(ctx, |state| {
        state.cur.screen = Some(key);
        state.cur.manual = false;
    });
}

/// As [`screen`], for a screen that places the focus itself: nothing takes
/// it when the screen opens or while it is on nothing (the player, whose
/// controls are hidden most of the time).
pub fn manual_screen(ctx: &Context, key: impl std::hash::Hash + std::fmt::Debug) {
    begin(ctx);
    let key = Id::new(key).value();
    with(ctx, |state| {
        state.cur.screen = Some(key);
        state.cur.manual = true;
    });
}

/// Open a group: every control registered until [`leave`] belongs to it.
pub fn enter(ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug, group: Group) {
    begin(ctx);
    let key = Id::new(("tenfoot-group", id));
    with(ctx, |state| {
        state.cur.groups.insert(key, group);
        state.stack.push(key);
    });
}

/// Close the group the last [`enter`] opened.
pub fn leave(ctx: &Context) {
    with(ctx, |state| {
        state.stack.pop();
    });
}

/// Name `response`'s control as the one that takes the focus when its screen
/// opens. The first control named in a frame wins.
pub fn default_focus(response: &Response) {
    begin(&response.ctx);
    with(&response.ctx, |state| {
        state.cur.default.get_or_insert(response.id);
    });
}

/// As [`default_focus`], for a control known by its id.
pub fn default_focus_id(ctx: &Context, id: Id) {
    begin(ctx);
    with(ctx, |state| {
        state.cur.default.get_or_insert(id);
    });
}

/// Make `response`'s control the one its group is entered at, whatever was
/// focused there last: the rail's row for the screen on show.
pub fn prefer(response: &Response) {
    with(&response.ctx, |state| {
        if let Some(group) = state.stack.last().copied() {
            state.memory.insert(group, response.id);
        }
    });
}

/// Say that `response`'s control uses some arrows itself while focused.
pub fn claim(response: &Response, claim: Claim) {
    with(&response.ctx, |state| {
        state.cur.claims.insert(response.id, claim);
    });
}

/// A screen that moves its own selection (see [`nav::Flow::Delegated`]) says
/// that `dir` has nowhere further to go from `from`: the focus leaves the
/// group that way at the next frame, if anything lies there.
pub fn exit(ctx: &Context, from: Id, dir: Dir) {
    with(ctx, |state| state.exit = Some((from, dir)));
    ctx.request_repaint();
}

/// Whether a screen has just opened and its focus is still to be placed:
/// the moment a screen that keeps its own selection (the grid) puts it back
/// where it was.
#[must_use]
pub fn opening(ctx: &Context) -> bool {
    begin(ctx);
    with(ctx, |state| state.pending.is_some())
}

/// Whether the last input was a key rather than the pointer.
#[must_use]
pub fn by_keyboard(ctx: &Context) -> bool {
    with(ctx, |state| state.keyboard)
}

/// Whether Back was asked for by something other than the keys every screen
/// already reads (Escape, Backspace, Alt+Left): a remote's or a keyboard's
/// Back key, or the mouse's back button.
#[must_use]
pub fn back_requested(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.key_pressed(Key::BrowserBack) || i.pointer.button_pressed(egui::PointerButton::Extra1)
    })
}

/// Record a focusable control for this frame, and bring it into view if the
/// keyboard has just put the focus on it. `rect` is the box its ring is
/// drawn round; `clip` is what its scroll area shows.
///
/// Called by the focus ring's functions, so a control that draws the ring is
/// navigable without knowing about this module.
pub fn register(response: &Response, rect: Rect, clip: Rect) {
    if !response.sense.is_focusable() {
        return;
    }
    let ctx = &response.ctx;
    begin(ctx);
    let ten_foot = active(ctx);
    let focused = response.has_focus();
    let gained = response.gained_focus();
    let id = response.id;
    let reveal = with(ctx, |state| {
        let group = state.stack.last().copied();
        let pointer_only = group
            .and_then(|key| state.cur.groups.get(&key))
            .is_some_and(|group| group.pointer_only);
        if pointer_only {
            return false;
        }
        let floating = group.is_none() && response.layer_id.order != egui::Order::Background;
        if !state.cur.items.iter().any(|item| item.id == id) {
            state.cur.items.push(nav::Item {
                id,
                rect: rect.union(response.rect),
                group,
                floating,
            });
        }
        let wanted = focused && (state.reveal == Some(id) || (gained && state.keyboard));
        if focused && state.reveal == Some(id) {
            state.reveal = None;
        }
        wanted
    });
    if reveal {
        let [desk, far] = REVEAL;
        let margin = if ten_foot { far } else { desk };
        // A scroll area that runs under the overscan margin (art does, to the
        // glass's edge) must stop the control short of it.
        let safe = layout::safe_area(ctx.content_rect(), layout::density(ctx).overscan());
        let mut target = response.clone();
        target.rect = Rect::from_min_max(
            egui::pos2(
                rect.min.x - margin - (safe.min.x - clip.min.x).max(0.0),
                rect.min.y - margin - (safe.min.y - clip.min.y).max(0.0),
            ),
            egui::pos2(
                rect.max.x + margin + (clip.max.x - safe.max.x).max(0.0),
                rect.max.y + margin + (clip.max.y - safe.max.y).max(0.0),
            ),
        );
        target.scroll_to_me(None);
    }
}
