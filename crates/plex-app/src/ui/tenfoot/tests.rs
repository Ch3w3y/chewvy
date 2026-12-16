//! The navigation rules, on rectangles laid out as the screens lay them out.

use std::collections::HashMap;

use egui::{pos2, vec2, Id, Rect};

use super::nav::{
    exit, jump, nearest, player_arrow, player_back, restore, reveal_offset, step, Dir, Group, Item,
    Jump, Map, PlayerArrow, PlayerBack, Screens, Step,
};

fn id(name: &str) -> Id {
    Id::new(name)
}

fn item(name: &str, x: f32, y: f32, w: f32, h: f32, group: Option<&str>) -> Item {
    Item {
        id: id(name),
        rect: Rect::from_min_size(pos2(x, y), vec2(w, h)),
        group: group.map(id),
        floating: false,
    }
}

/// Home as it is drawn at 1280x720: the rail's column, the hero's two
/// buttons, and two shelves of cards that run past the right edge.
struct Home {
    items: Vec<Item>,
    groups: HashMap<Id, Group>,
    memory: HashMap<Id, Id>,
    page: Option<Id>,
}

impl Home {
    fn new() -> Self {
        let mut items = vec![
            item("rail-search", 12.0, 100.0, 196.0, 36.0, Some("rail")),
            item("rail-home", 12.0, 150.0, 196.0, 36.0, Some("rail")),
            item("rail-films", 12.0, 220.0, 196.0, 32.0, Some("rail")),
            item("rail-shows", 12.0, 254.0, 196.0, 32.0, Some("rail")),
            item("rail-settings", 12.0, 660.0, 196.0, 36.0, Some("rail")),
            item("hero-play", 268.0, 300.0, 120.0, 44.0, Some("hero")),
            item("hero-details", 400.0, 300.0, 110.0, 44.0, Some("hero")),
        ];
        for shelf in 0..2 {
            for card in 0..6 {
                items.push(item(
                    &format!("s{shelf}c{card}"),
                    268.0 + card as f32 * 276.0,
                    440.0 + shelf as f32 * 230.0,
                    260.0,
                    146.0,
                    Some(&format!("shelf{shelf}")),
                ));
            }
        }
        let mut groups = HashMap::new();
        groups.insert(id("rail"), Group::column().sealed().chrome());
        groups.insert(id("hero"), Group::row());
        groups.insert(id("shelf0"), Group::row().remembering());
        groups.insert(id("shelf1"), Group::row().remembering());
        Self {
            items,
            groups,
            memory: HashMap::new(),
            page: None,
        }
    }

    fn map(&self) -> Map<'_> {
        Map {
            items: &self.items,
            groups: &self.groups,
            memory: &self.memory,
            page: self.page,
        }
    }

    fn go(&self, from: &str, dir: Dir) -> Step {
        step(&self.map(), id(from), dir)
    }
}

#[test]
fn left_and_right_step_along_a_shelf_in_the_order_drawn() {
    let home = Home::new();
    assert_eq!(home.go("s0c0", Dir::Right), Step::To(id("s0c1")));
    assert_eq!(home.go("s0c3", Dir::Left), Step::To(id("s0c2")));
    // The fifth card is off the right edge of a 1280-point window; it is
    // still the next card.
    assert_eq!(home.go("s0c3", Dir::Right), Step::To(id("s0c4")));
}

#[test]
fn right_at_a_shelfs_last_card_stays_and_does_not_wrap() {
    let home = Home::new();
    assert_eq!(home.go("s0c5", Dir::Right), Step::Stay);
    assert_eq!(home.go("hero-details", Dir::Right), Step::Stay);
}

#[test]
fn left_at_a_shelfs_first_card_goes_to_the_rail() {
    let mut home = Home::new();
    // With nothing preferred, the rail row nearest the card.
    assert!(matches!(home.go("s1c0", Dir::Left), Step::To(to) if to == id("rail-settings")));
    // The rail is entered at the row for the screen on show.
    home.groups
        .insert(id("rail"), Group::column().sealed().chrome().remembering());
    home.memory.insert(id("rail"), id("rail-home"));
    assert_eq!(home.go("s1c0", Dir::Left), Step::To(id("rail-home")));
    assert_eq!(home.go("hero-play", Dir::Left), Step::To(id("rail-home")));
}

#[test]
fn the_rail_is_a_column_with_walls_at_both_ends() {
    let home = Home::new();
    assert_eq!(home.go("rail-home", Dir::Down), Step::To(id("rail-films")));
    assert_eq!(home.go("rail-films", Dir::Up), Step::To(id("rail-home")));
    assert_eq!(home.go("rail-search", Dir::Up), Step::Stay);
    assert_eq!(home.go("rail-settings", Dir::Down), Step::Stay);
    // Nothing lies left of the rail.
    assert_eq!(home.go("rail-home", Dir::Left), Step::Stay);
}

#[test]
fn right_from_the_rail_enters_the_page_where_it_was_left() {
    let mut home = Home::new();
    // With no memory, the nearest control of the page.
    assert_eq!(home.go("rail-films", Dir::Right), Step::To(id("hero-play")));
    home.page = Some(id("s1c2"));
    assert_eq!(home.go("rail-films", Dir::Right), Step::To(id("s1c2")));
    // A remembered control that is no longer drawn is not a destination.
    home.page = Some(id("gone"));
    assert_eq!(home.go("rail-films", Dir::Right), Step::To(id("hero-play")));
}

#[test]
fn down_from_the_hero_reaches_the_first_shelf_and_up_returns() {
    let home = Home::new();
    assert_eq!(home.go("hero-play", Dir::Down), Step::To(id("s0c0")));
    assert_eq!(home.go("s0c0", Dir::Up), Step::To(id("hero-play")));
    assert_eq!(home.go("s0c0", Dir::Down), Step::To(id("s1c0")));
    // Nothing is under the last shelf.
    assert_eq!(home.go("s1c0", Dir::Down), Step::Stay);
}

#[test]
fn a_shelf_is_entered_at_the_column_it_was_left_at() {
    let mut home = Home::new();
    home.memory.insert(id("shelf0"), id("s0c3"));
    assert_eq!(home.go("hero-play", Dir::Down), Step::To(id("s0c3")));
    assert_eq!(home.go("s1c0", Dir::Up), Step::To(id("s0c3")));
    // Memory of a card that has gone falls back to the nearest one.
    home.memory.insert(id("shelf0"), id("removed"));
    assert_eq!(home.go("hero-play", Dir::Down), Step::To(id("s0c0")));
    // A card remembered by another shelf is not this shelf's.
    home.memory.insert(id("shelf0"), id("s1c4"));
    assert_eq!(home.go("hero-play", Dir::Down), Step::To(id("s0c0")));
}

#[test]
fn straight_ahead_wins_over_nearer_but_off_to_a_side() {
    let items = [
        item("from", 400.0, 100.0, 100.0, 40.0, None),
        // 30 points below, but well off to the right.
        item("aside", 700.0, 170.0, 100.0, 40.0, None),
        // 200 points below, in the same column.
        item("under", 400.0, 340.0, 100.0, 40.0, None),
    ];
    let from = Rect::from_min_size(pos2(400.0, 100.0), vec2(100.0, 40.0));
    assert_eq!(
        nearest(items.iter().skip(1), from, Dir::Down),
        Some(id("under"))
    );
    // With nothing in the column, the one off to the side is still below.
    assert_eq!(
        nearest(items.iter().skip(1).take(1), from, Dir::Down),
        Some(id("aside"))
    );
}

#[test]
fn only_controls_beyond_the_focused_one_count() {
    let items = [
        item("left", 100.0, 100.0, 80.0, 40.0, None),
        item("right", 400.0, 100.0, 80.0, 40.0, None),
        item("above", 250.0, 20.0, 80.0, 40.0, None),
        // Overlaps the focused control: neither left nor right of it.
        item("over", 240.0, 110.0, 100.0, 40.0, None),
    ];
    let from = Rect::from_min_size(pos2(250.0, 100.0), vec2(80.0, 40.0));
    assert_eq!(nearest(items.iter(), from, Dir::Left), Some(id("left")));
    assert_eq!(nearest(items.iter(), from, Dir::Right), Some(id("right")));
    assert_eq!(nearest(items.iter(), from, Dir::Up), Some(id("above")));
    assert_eq!(nearest(items.iter(), from, Dir::Down), None);
    // A broken rectangle is never a destination.
    let broken = [Item {
        id: id("nan"),
        rect: Rect::NAN,
        group: None,
        floating: false,
    }];
    assert_eq!(nearest(broken.iter(), from, Dir::Right), None);
}

#[test]
fn the_arrows_do_not_land_on_floating_chrome() {
    let mut home = Home::new();
    home.items.push(Item {
        floating: true,
        ..item("window-close", 1230.0, 4.0, 40.0, 40.0, None)
    });
    // The window buttons are above the hero's row and to its right.
    assert_eq!(home.go("hero-details", Dir::Up), Step::Stay);
    assert_eq!(home.go("hero-details", Dir::Right), Step::Stay);
}

#[test]
fn a_column_inside_a_page_lets_the_focus_out_at_its_ends() {
    let items = vec![
        item("season-1", 300.0, 100.0, 90.0, 32.0, Some("seasons")),
        item("season-2", 400.0, 100.0, 90.0, 32.0, Some("seasons")),
        item("ep-1", 300.0, 160.0, 800.0, 90.0, Some("episodes")),
        item("ep-2", 300.0, 260.0, 800.0, 90.0, Some("episodes")),
        item("cast-1", 300.0, 400.0, 120.0, 160.0, Some("cast")),
    ];
    let mut groups = HashMap::new();
    groups.insert(id("seasons"), Group::row().remembering());
    groups.insert(id("episodes"), Group::column());
    groups.insert(id("cast"), Group::row());
    let mut memory = HashMap::new();
    memory.insert(id("seasons"), id("season-2"));
    let map = Map {
        items: &items,
        groups: &groups,
        memory: &memory,
        page: None,
    };
    assert_eq!(step(&map, id("ep-1"), Dir::Down), Step::To(id("ep-2")));
    assert_eq!(step(&map, id("ep-2"), Dir::Down), Step::To(id("cast-1")));
    // Up from the first episode returns to the season that was chosen.
    assert_eq!(step(&map, id("ep-1"), Dir::Up), Step::To(id("season-2")));
    assert_eq!(step(&map, id("season-1"), Dir::Down), Step::To(id("ep-1")));
}

#[test]
fn a_menu_traps_the_focus_until_it_closes() {
    let mut home = Home::new();
    home.items.extend([
        item("menu-a", 300.0, 200.0, 200.0, 32.0, Some("menu")),
        item("menu-b", 300.0, 234.0, 200.0, 32.0, Some("menu")),
    ]);
    home.groups.insert(id("menu"), Group::column().trapping());
    let map = home.map();
    assert_eq!(map.trap(), Some(id("menu")));
    assert_eq!(map.trap_entry(id("menu")), Some(id("menu-a")));
    assert_eq!(step(&map, id("menu-a"), Dir::Down), Step::To(id("menu-b")));
    assert_eq!(step(&map, id("menu-b"), Dir::Down), Step::Stay);
    assert_eq!(step(&map, id("menu-a"), Dir::Up), Step::Stay);
    // Nothing outside is reachable from inside, and nothing inside from out.
    assert_eq!(step(&map, id("menu-a"), Dir::Left), Step::Stay);
    assert_eq!(step(&map, id("menu-a"), Dir::Right), Step::Stay);
    assert!(!matches!(
        step(&map, id("hero-play"), Dir::Down),
        Step::To(to) if to == id("menu-a") || to == id("menu-b")
    ));
    // The row the menu had checked is where it opens.
    home.memory.insert(id("menu"), id("menu-b"));
    assert_eq!(home.map().trap_entry(id("menu")), Some(id("menu-b")));
    assert_eq!(Home::new().map().trap(), None);
}

#[test]
fn a_grid_moves_its_own_selection_and_the_engine_takes_the_way_out() {
    let items = vec![
        item("rail-films", 12.0, 220.0, 196.0, 32.0, Some("rail")),
        item("chip-sort", 268.0, 90.0, 120.0, 32.0, Some("chips")),
        item("chip-unwatched", 400.0, 90.0, 110.0, 32.0, Some("chips")),
        item("p0", 268.0, 150.0, 150.0, 280.0, Some("posters")),
        item("p1", 434.0, 150.0, 150.0, 280.0, Some("posters")),
        item("p6", 268.0, 446.0, 150.0, 280.0, Some("posters")),
    ];
    let mut groups = HashMap::new();
    groups.insert(id("rail"), Group::column().sealed().chrome());
    groups.insert(id("chips"), Group::row());
    groups.insert(id("posters"), Group::delegated());
    let memory = HashMap::new();
    let map = Map {
        items: &items,
        groups: &groups,
        memory: &memory,
        page: None,
    };
    // Inside the grid every arrow is the grid's.
    for dir in [Dir::Left, Dir::Right, Dir::Up, Dir::Down] {
        assert_eq!(step(&map, id("p1"), dir), Step::Pass);
    }
    // Past its edges the engine finds what lies that way, never a poster.
    assert_eq!(
        exit(&map, id("p1"), Dir::Up),
        Step::To(id("chip-unwatched"))
    );
    assert_eq!(exit(&map, id("p0"), Dir::Left), Step::To(id("rail-films")));
    assert_eq!(exit(&map, id("p6"), Dir::Left), Step::To(id("rail-films")));
    assert_eq!(exit(&map, id("p6"), Dir::Down), Step::Stay);
    // And the grid is entered from outside by position.
    assert_eq!(step(&map, id("chip-sort"), Dir::Down), Step::To(id("p0")));
}

#[test]
fn home_end_and_the_page_keys_move_within_a_row_or_a_column() {
    let home = Home::new();
    let map = home.map();
    assert_eq!(jump(&map, id("s0c2"), Jump::First), Some(id("s0c0")));
    assert_eq!(jump(&map, id("s0c2"), Jump::Last), Some(id("s0c5")));
    assert_eq!(
        jump(&map, id("rail-search"), Jump::By(2)),
        Some(id("rail-films"))
    );
    // A page past the end stops at the end; at the end nothing moves.
    assert_eq!(
        jump(&map, id("rail-films"), Jump::By(5)),
        Some(id("rail-settings"))
    );
    assert_eq!(jump(&map, id("rail-settings"), Jump::By(5)), None);
    assert_eq!(
        jump(&map, id("rail-films"), Jump::By(-5)),
        Some(id("rail-search"))
    );
    assert_eq!(jump(&map, id("s0c0"), Jump::First), None);
    assert_eq!(jump(&map, id("unknown"), Jump::Last), None);
}

#[test]
fn a_screen_with_no_default_starts_at_its_first_page_control() {
    let home = Home::new();
    // Not the rail, though the rail is higher up and further left.
    assert_eq!(home.map().first_of_page(), Some(id("hero-play")));
}

#[test]
fn opening_a_screen_restores_its_focus_or_takes_its_default() {
    let (kept, play, first) = (id("poster-9"), id("play"), id("back"));
    assert_eq!(
        restore(Some(kept), Some(play), Some(first), false),
        Some(kept)
    );
    assert_eq!(restore(None, Some(play), Some(first), false), Some(play));
    // A page that has drawn only its chrome waits for its default...
    assert_eq!(restore(None, None, Some(first), false), None);
    // ...and takes its first control once it has settled without one.
    assert_eq!(restore(None, None, Some(first), true), Some(first));
    assert_eq!(restore(None, None, None, true), None);
}

#[test]
fn back_returns_to_the_control_each_screen_was_left_on() {
    let mut screens = Screens::default();
    let (library, title) = (1_u64, 2_u64);
    screens.remember(library, id("poster-3"));
    screens.remember(library, id("poster-9"));
    // Enter opens the title; its own focus is its own.
    screens.remember(title, id("play"));
    screens.remember(title, id("season-2"));
    // Back: the library still knows its poster, and the title, opened again,
    // its season.
    assert_eq!(screens.get(library), Some(id("poster-9")));
    assert_eq!(screens.get(title), Some(id("season-2")));
    assert_eq!(screens.get(3), None);
}

#[test]
fn the_oldest_screens_are_forgotten_first() {
    let mut screens = Screens::default();
    for screen in 0..200_u64 {
        screens.remember(screen, id("x"));
    }
    assert_eq!(screens.get(0), None);
    assert_eq!(screens.get(199), Some(id("x")));
    // A screen visited again is no longer the oldest.
    let mut screens = Screens::default();
    screens.remember(0, id("first"));
    for screen in 1..64_u64 {
        screens.remember(screen, id("x"));
    }
    screens.remember(0, id("again"));
    screens.remember(1000, id("x"));
    assert_eq!(screens.get(0), Some(id("again")));
    assert_eq!(screens.get(1), None);
}

#[test]
fn a_row_out_of_view_is_scrolled_to_by_the_least_movement() {
    // A 600-point viewport at offset 1000 shows 1000..1600.
    assert_eq!(reveal_offset(1000.0, 600.0, 1100.0, 1400.0, 40.0), None);
    // Below the fold: it arrives at the bottom, the margin clear.
    assert_eq!(
        reveal_offset(1000.0, 600.0, 1500.0, 1800.0, 40.0),
        Some(1240.0)
    );
    // Above: at the top.
    assert_eq!(
        reveal_offset(1000.0, 600.0, 700.0, 1000.0, 40.0),
        Some(660.0)
    );
    // The first row cannot scroll past the start.
    assert_eq!(reveal_offset(200.0, 600.0, 0.0, 300.0, 40.0), Some(0.0));
    // A row taller than the room shows its top, with no margin to give.
    assert_eq!(reveal_offset(0.0, 300.0, 500.0, 900.0, 40.0), Some(600.0));
    assert_eq!(reveal_offset(f32::NAN, 600.0, 0.0, 10.0, 40.0), None);
}

#[test]
fn back_in_the_player_closes_the_innermost_thing_first() {
    // (menu, info, on controls, fullscreen, ten-foot)
    assert_eq!(
        player_back(true, true, true, true, true),
        PlayerBack::CloseMenu
    );
    assert_eq!(
        player_back(false, true, true, true, true),
        PlayerBack::CloseInfo
    );
    // A ten-foot layout lets go of the controls, then leaves the player; it
    // never drops out of full screen.
    assert_eq!(
        player_back(false, false, true, true, true),
        PlayerBack::HideControls
    );
    assert_eq!(
        player_back(false, false, false, true, true),
        PlayerBack::Leave
    );
    // At a desk Escape leaves full screen first, focus or not.
    assert_eq!(
        player_back(false, false, true, true, false),
        PlayerBack::LeaveFullscreen
    );
    assert_eq!(
        player_back(false, false, false, false, false),
        PlayerBack::Leave
    );
}

#[test]
fn the_players_arrows_seek_until_the_focus_is_on_a_control() {
    assert_eq!(player_arrow(Dir::Left, false), PlayerArrow::Seek(-10.0));
    assert_eq!(player_arrow(Dir::Right, false), PlayerArrow::Seek(10.0));
    assert_eq!(player_arrow(Dir::Up, false), PlayerArrow::ShowControls);
    assert_eq!(player_arrow(Dir::Down, false), PlayerArrow::ShowControls);
    for dir in [Dir::Left, Dir::Right, Dir::Up, Dir::Down] {
        assert_eq!(player_arrow(dir, true), PlayerArrow::Navigate);
    }
}
