# UI review: polish, controls, HiDPI, window sizes and a ten-foot mode

A review of Chewvy's interface as it runs, with the fixes that were made
alongside it and a design for the ones that were not.

## How this was done

The real app was run headless (Xvfb, Mesa llvmpipe) against a stand-in
Jellyfin server holding 80 films and 12 series with generated artwork, and
driven through `PLEX_APP_DRIVE` (`crates/plex-app/src/shell/drive.rs`). Each
screen was captured at these window sizes:

| Name | Physical pixels | Scale | Points | Stands for |
|---|---|---|---|---|
| `min960` | 960x560 | 1 | 960x560 | The smallest window the host allows |
| `l1366s125` | 1366x768 | 1.25 | 1093x614 | A small laptop at 125% |
| `d1280` | 1280x800 | 1 | 1280x800 | The default window |
| `d1080` | 1920x1080 | 1 | 1920x1080 | A desktop monitor |
| `d1080s15` | 1920x1080 | 1.5 | 1280x720 | A laptop at 150% |
| `d1440` | 2560x1440 | 1 | 2560x1440 | A 1440p monitor |
| `uw3440` | 3440x1440 | 1 | 3440x1440 | 21:9 |
| `suw5120` | 5120x1440 | 1 | 5120x1440 | 32:9 |
| `port1080` | 1080x1920 | 1 | 1080x1920 | A rotated monitor |
| `tv4k2x` | 3840x2160 | 2 | 1920x1080 | A 4K screen the system scales by 2 |
| `tv4k1x` | 3840x2160 | 1 | 3840x2160 | A 4K television the system does not scale |

Screenshot names below are `<name>-<screen>.png`. They are not committed:
they were made from generated art and are not for publication.

Limits of the method:

- Only a Jellyfin source was run. The Plex screens (pairing, the server
  picker, rooms) were read in code and in `docs/media/`.
- The player did not stay open in the headless session (no audio device, and
  the container's libmpv is older than the app expects), so the player
  overlay was reviewed from `ui/player/` and `docs/media/player.jpg`.
- No television, remote or game pad was used. The ten-foot section is a
  design, checked against the 4K captures and against egui's zoom.
- Windows and macOS were not run.

## Summary

The interface is in good shape where most clients are weak: one token set,
neutral states, a focus ring on every control, crisp fractional scaling, and
artwork fetched at the pixel size it is drawn. What it lacks is everything
that depends on the window: nothing but the grid's column count adapts, and
there is no way to drive Home, a detail page or the player without a pointer.

Ranked by what a user meets first:

| # | Finding | Area | Status |
|---|---|---|---|
| 1 | A detail page reserved its head twice, leaving about 450 points of nothing before Seasons or Cast | Layout | Fixed |
| 2 | No ten-foot mode: on an unscaled 4K television the type is a third of the size it needs, and only the grid answers the arrow keys | TV | Designed, foundations landed |
| 3 | Tab starts on the window's minimise button on every screen | Focus | Fixed (window buttons drawn last) |
| 4 | The wheel does nothing in a page's 48-point gutters | Controls | Fixed (the wheel over a gutter scrolls the page) |
| 5 | The hero filled a short window, hiding that Home goes on | Layout | Fixed |
| 6 | A season with no episodes showed loading rows for ever | Integrations | Fixed |
| 7 | The rail is 248 points at every width: 26% of the smallest window | Layout | Done (icon strip below 1100 points) |
| 8 | Nothing caps a page's width: 27 poster columns at 32:9, text columns stranded at the left | Layout | Fixed (`CONTENT_MAX` applied to the page) |
| 9 | Quiet links over artwork sank into it | Polish | Fixed |
| 10 | Episode text was 360 points wide however wide the page | Layout | Fixed |
| 11 | Home, detail pages and the player have no arrow-key navigation, and opening a page does not move the focus to its main action | Focus | Designed |
| 12 | Interface zoom works (Ctrl +/-) but is not documented, offered in Settings or remembered | HiDPI | Done (Settings > Interface, remembered) |
| 13 | Scrolled detail text is cut by a hard line under the Back row; scroll bars are hidden there and on Home | Polish | Open |
| 14 | Settings is one 720-point column pinned left | Layout | Fixed (centred from `Class::Wide`) |
| 15 | Player controls cannot be reached by keyboard except by Tab; arrows always seek | TV | Designed |

## 1. Layout across window sizes and shapes

### 1.1 A detail page's head was counted twice (fixed)

`detail/head.rs` places its text and buttons at positions of its own, then
reserves the head's height. One control, the "Use as background" link, was
laid out by a child `Ui`, which already moves the parent's cursor to the
bottom of the head. The reservation then added the whole head again. Every
detail page had a second, empty head under the first: Cast started at 916
points in a 1080-point window (`d1080-detail.png`), and in the smallest window
a show's seasons were more than a screen below its title
(`min960-show2.png`). The committed `docs/media/detail.jpg` shows the same
hole.

Fix: `head::show` reserves only what is left of the head
(`detail/head.rs:95-116`, `remaining`). Seasons and Cast now start one gap
under the buttons (`after-min960-show.png`, `tv4k2x-detail.png`).

`site/tools/capture/tour.py` scrolls a show page by 330 points before its
capture; that offset now shows more of the episode list than it did and may
want lowering when the site's captures are next made.

### 1.2 The hero filled a short window (fixed)

`hero::height` was 60% of the window clamped to 440..560 points. In the
560-point minimum window the floor won: the hero took 79% of the height and
the first shelf showed only its title (`min960-home.png`). A person opening
the app in a small window could not see that Home has shelves.

Fix: the floor is 360 points and the hero never leaves less than 200 points
under it (`hero.rs:23-48`). The summary gives up lines when the block would
not fit (`hero/block.rs`, `summary_rows`), so the title, meta line and buttons
always show and the block cannot run down into the shelf, which the old floor
did not prevent for a title with a logo and an episode line
(`after-min960-home.png`). Windows 800 points tall and taller are unchanged.

### 1.3 The rail does not adapt

`rail::WIDTH` is 248 points (`rail.rs:18`, applied at `rail.rs:212`). At the
960-point minimum (`shell/host.rs:117`) that is 26% of the window: the grid
shows three posters a row and one row (`min960-library.png`). At 5120 points
it is under 5% and its type is the same size.

Plex HTPC and Jellyfin Media Player collapse the sidebar to icons and expand
it on focus; Infuse and the Apple TV app use a top tab bar that costs no
width. Proposed:

- Below `theme::layout::COMPACT_BELOW` (1100 points) the rail draws as a
  64-point icon strip: the mark, a search icon, Home, one icon per server
  that opens its libraries as a menu, Settings. `Class::of(window.width())`
  in `theme/layout.rs` is the test.
- `rail::show` already owns its width; `grid::content_width(window, rail)`
  takes the rail width as an argument, so `app/browse.rs` passes
  `rail::width(class)` instead of `rail::WIDTH`.
- The library rows need an icon each (film, television) from the icon set.

This was not implemented: the callers that pass `rail::WIDTH` are in
`ui/app/*.rs`, which another stream holds.

### 1.4 Nothing caps a page's width

The page gutter is 48 points at every width (`app.rs:621-627`). At 32:9 the
grid lays 27 columns edge to edge (`suw5120-library.png`); a shelf's cards
start at the far left under a title while its pager arrow is 4,800 points
away; the hero's pager dots sit in the far right corner
(`uw3440-home.png`). Infuse and Plex cap the content column and let the
artwork alone run full width.

`theme::layout::gutters(width, gutter)` answers the two gutters for a panel:
48 points until the content would pass `CONTENT_MAX` (2400 points), then
equal and growing. Applying it is a change to the `CentralPanel` margin in
`app.rs` (see "Changes for files held by another stream").

### 1.5 Text columns

- Episode rows laid their text 360 points wide in every window, so a
  3440-point window showed two cut lines of summary beside 2,700 points of
  nothing (`uw3440-show2.png`). Fixed: the text takes the room up to the
  640-point reading width (`detail/drawing.rs`, `episode_text`;
  `theme::layout::reading_width`). The smallest window is unchanged.
- On a wide window episodes are still one column. Two columns from
  `Class::Wide` would halve the scrolling; not done.
- Settings is one 720-point column at the left edge
  (`app/settings.rs:16`); at 1920 points more than half the window is empty
  (`d1080-settings2.png`). Centre the column from `Class::Wide`, or put the
  section list in a second column as Infuse and Kodi do. The background tiles
  are four to a row and leave a 36-point ragged edge inside the column; five
  tiles of 126 points would fill it.
- The hero's text column (600 points) and a detail page's (620) are fixed.
  On an unscaled 4K screen they are a small block in the top-left corner
  (`tv4k1x-home.png`). That is the scale problem of section 5, not a layout
  one.

### 1.6 Portrait

A 1080x1920 window works: Home's shelves page sideways, the grid is five
columns, a detail page stacks (`port1080-*.png`). The hero keeps its 560
ceiling, so it is 29% of the height and the rest is shelves, which is right.
Nothing to fix but the rail, as above.

### 1.7 Shelves that do not fill a wide window

A shelf with seven cards in a 3440-point window ends a third of the way
across (`uw3440-home.png`). The cards are a fixed 260x146 or 150x225
(`home.rs:18-20`). Scaling the card with the width class (for example 300x169
from `Class::Wide`) would use the room and help the ten-foot layout; the
artwork loader already asks for the size drawn, so nothing else changes.

## 2. Controls: targets, states, focus

### 2.1 What is right

- One `Look` (pointed at, pressed, focused) drives every control, and the
  three button kinds are consistent across screens.
- Every focusable control draws the same 2-point ring, and
  `controls::ring_the_rest` rings anything that forgot to.
- States use brightness and fill, never hue, so they hold over any artwork.

### 2.2 Tab starts in the window buttons

`chrome::controls` is called before any screen is drawn (`app.rs:481`), and
egui gives the Tab key to widgets in the order they are registered. The
first Tab on every screen lands on minimise, the second on maximise, the
third on close (`d1280-detail-tab1.png`, `d1280-detail-tab3.png`). A keyboard
user is three presses from the rail and one Enter from closing the app.

Fix: call `chrome::controls` after the screens, next to
`controls::ring_the_rest` (`app.rs:633`). The buttons are drawn in a
foreground `Area`, so they still sit above everything. The module comment in
`chrome.rs` already says they are called last.

### 2.3 Opening a page does not move the focus

Enter on a grid poster opens its detail page, and the focus is left on
nothing (`d1280-detail-keys.png`): the next Tab goes to the window buttons.
Every reference client puts the focus on Play or Resume. The primary button
of a detail page and of the hero should ask for the focus on the frame the
page opens when the page was opened by key. The grid already keeps the
keyboard selection and egui's focus on the same card
(`grid/poster.rs:70`); the same pattern applies.

### 2.4 Arrow keys

Only the grid and the search results move with the arrows
(`grid.rs:589-632`, `app/search.rs:382`). Home's shelves and hero, a detail
page's buttons, seasons, episodes and cast, Settings and the rail answer Tab
alone. Tab order through Home is every card of every shelf in turn, so the
third shelf is dozens of presses away. See the navigation map in section 5.

### 2.5 The wheel is dead in the gutters

A page's gutters are the central panel's inner margin (`app.rs:621-627`), so
a page's scroll area does not cover them. With the pointer in the 48 points
beside the window's right edge, where a scroll bar would be, the wheel does
nothing (`d1280-settings2.png` is the same frame as `d1280-settings.png`
after 700 points of wheel). The capture script works round this by moving
the pointer to the page's middle first.

Fix: give the panel no side margin and let each page's scroll area pad its
own content, or keep the margin and forward a wheel over the gutters to the
page. The first is the simpler: `grid`, `home`, `detail`, Settings and
Search each wrap their content in one scroll area already.

### 2.6 Target sizes

All pointer targets meet WCAG 2.2's 24-point minimum. The smallest:

| Control | Box | Where |
|---|---|---|
| Hero pager dot | 24x24 | `hero.rs` `DOT_BOX` |
| Seek bar | full width x 20 | `player/bar.rs:76-79` |
| Volume track | 110x20 | `player/bar.rs:301-304` |
| Switch | 40x22 drawn, whole row clickable | `controls/choice.rs:22-27` |
| Chip | 32 high | `chips.rs:19` |
| Quiet button | 32 high | `controls.rs` |
| Library row in the rail | 32 high | `rail.rs:22` |
| Segmented choice | 32 high | `controls/choice.rs:37` |
| Button, field | 40 high | `controls.rs:40` |
| Window button | 40x40 | `chrome.rs:28` |

None of these is large enough for a remote's focus highlight to read from a
sofa; `theme::layout::TEN_FOOT_TARGET` (48 points) is the floor the ten-foot
layout would hold them to, which the 1.5x zoom of that mode already gives
every control of 32 points and up.

### 2.7 Disabled state

There is no disabled look. While an item plays, the play affordances drop
their click sense and look the same (`detail/drawing.rs:361-363`,
`home/card.rs:101-103`). This is only reachable with the player open, so it
is cosmetic today, but a `Look::disabled` (label at `muted`, no hover fill,
default cursor) is needed before any setting can be greyed out.

### 2.8 Scroll bars

A detail page and Home hide their scroll bar
(`detail/drawing.rs:58`, `home.rs:502`). With the head fixed (1.1) the next
section now shows under the fold in most windows, which is the better cue.
Settings shows the thin floating bar (`d1080-settings2.png`); the same bar
on a detail page would cost nothing.

## 3. Visual polish and consistency

- **Quiet links over artwork (fixed).** "Use as background" and "Show all
  cast" are text-only buttons in the secondary grey, drawn straight over an
  item's art with no shadow (`d1280-detail-tab1.png`, where it crosses a
  bright part of the picture). `Button::over_art` draws a quiet button in the
  caption ink used over art and over the theme's art shadows
  (`controls.rs:193-202`, `quiet_ink`); both links use it
  (`after1280-zoomed.png`).
- **Hard clip under the Back row.** A detail page scrolls under a 72-point
  row that holds the Back button (`app.rs:721`). The art runs to the top but
  the text is clipped at the row's lower edge, so a line is sliced through
  the middle as it passes (`d1080-show2.png`, the meta line at the top).
  Fade the top 24 points of the scroll area's content to transparent, or
  give the Back button a glass plate the width of the page once the page has
  scrolled.
- **Shelf titles carry the server's name.** "Continue Watching ·
  1e2cae5acadd" repeats the server on every shelf even with one server
  connected (`d1280-home.png`); the card's corner badge says the same. Show
  the suffix only when more than one source is connected.
- **A server with no friendly name** shows its host id in the switcher, the
  rail caption and every shelf. Offer a rename in Sources.
- **Radii.** Cards and buttons are 8, sections 12, dialogs and menus 12 or
  16, the sign-in card 24. Four radii is one more than needed; 12 and 16
  could be one token.
- **Type.** Sizes outside the scale are written inline: 12.5, 14, 15, 15.5
  and 16 (`detail/head.rs`, `hero/block.rs`). They read fine; they will not
  follow a change to the scale. Name them (`art_body`, `art_meta`) in
  `theme.rs`.
- **Episode progress** is a bar on the thumbnail and "Resume · 30 min left"
  in the meta line; a watched episode has only a tick on the thumbnail. A
  quieter title for watched episodes, as Infuse does, makes "where was I"
  readable down the column.

## 4. HiDPI

Checked at 1.0, 1.25, 1.5 and 2.0 by magnifying the captures
(`zoom-l1366s125-*.png`, `zoom-d1080s15-rail-rule.png`):

- Text is crisp at every factor.
- Icons are rasterised at the pixel size they are drawn
  (`marks/icon.rs:151`) and placed on whole pixels.
- Hairlines are one device pixel at 1.25 and two at 1.5, without a soft edge.
- Posters, thumbnails and backdrops are asked for at the physical size they
  are drawn, rounded up to 64 pixels (`images.rs:117`): a 174-pixel poster
  asks for 192, a 262-pixel one at 1.5x asks for 320, a hero asks for the
  window's width up to 3840.

Nothing needed fixing. Two notes:

- **Interface zoom.** egui's own Ctrl + plus, Ctrl + minus and Ctrl + 0 work
  in the app and the layout holds at 1.2x (`after1280-zoomed.png`). It was
  documented nowhere, is not offered in Settings and is not remembered.
  `docs/KEYBOARD.md` now lists the keys. A "Interface size" row in Settings
  that stores the factor is the smallest useful step, and it is what the
  ten-foot mode is built on.
- **Linux X11 at 4K.** winit takes the scale from `Xft.dpi`. A television on
  an HTPC is very often 3840x2160 at 96 dpi, which gives `tv4k1x-home.png`:
  13-point meta text is 13 pixels tall on a screen read from three metres.
  This is the single largest problem a television user meets, and zoom is
  the fix.

## 5. A ten-foot (television) mode

### What the best clients do that Chewvy does not

| | Infuse / Apple TV | Plex HTPC | Kodi | Jellyfin Media Player | Chewvy today |
|---|---|---|---|---|---|
| Type sized for 3 m | Yes | Yes | Yes | TV layout | No |
| Everything by D-pad | Yes | Yes | Yes | Yes | Grid and search only |
| Focus always visible and never lost | Yes | Yes | Yes | Mostly | Ring exists; focus is dropped on page change |
| Focused card grows or lifts | Yes | Yes | Skin | Yes | Ring only |
| Overscan-safe margins | System | Setting | Setting (calibration) | No | No |
| Back is one key everywhere | Menu | Esc/Back | Back | Esc | Esc, yes |
| Starts full screen | Yes | Yes | Yes | Option | No |
| Game pad / CEC / remote | Yes | Yes | Yes | Yes | No |
| Player controls by D-pad | Yes | Yes | Yes | Yes | Shortcuts only |
| Screensaver / dim when idle | System | Yes | Yes | No | No |

### How it is entered

- **Settings > Interface > Layout**: Desktop, Television. Stored in
  `settings.json` beside the poster size.
- **`--tv`** on the command line and `CHEWVY_LAYOUT=tv` in the environment,
  for an HTPC's autostart entry. Either also starts full screen.
- **F10** switches between the two on any screen, as F11 does full screen,
  so a laptop plugged into a television is one key away.
- Offered once, not assumed: the first time the window goes full screen on a
  display 3840 pixels wide whose scale factor is 1, a notice asks "Using a
  television? Switch to the TV layout", with Switch and Not now.

### Layout tokens

`theme::layout` holds the tokens (landed, with tests):

| Token | Value | Use |
|---|---|---|
| `Density::TenFoot` | | The mode, read wherever a measure differs |
| `ten_foot_zoom(physical_height, native_scale)` | 1080p: 1.5, 4K at 1x: 3, 4K at 2x: 1.5 | Passed to `Context::set_zoom_factor`, so the screen is always 1280x720 points |
| `TEN_FOOT_HEIGHT` | 720 points | The design height the zoom works to |
| `OVERSCAN` / `Density::overscan()` | 5% | The title-safe margin |
| `safe_area(screen, overscan)` | 64 and 36 points at 1280x720 | Where text and controls may go; art still runs to the edge |
| `TEN_FOOT_TARGET` / `Density::min_target()` | 48 points | The smallest focusable box |

With the screen fixed at 1280x720 points, the mode is the existing layout at
a known size plus these differences:

- **No window chrome.** The window buttons are not drawn; the mode is full
  screen. Quit is a row in Settings and at the foot of the rail.
- **Rail as an overlay.** The page takes the full width. The rail is a
  64-point icon strip inside the safe area that widens to 280 points over
  the page while it holds the focus (the compact rail of 1.3, reused).
- **Body type 17 points** (25.5 pixels at 1080p, 0.48 degrees at 3 m), meta
  15, captions 14, from one multiplier on the type scale in
  `theme::text_styles`, so no screen sets a size of its own.
- **Cards**: shelf cards 300x169 and posters 180x270, four and six to a row
  inside the safe area. Grid poster size setting is ignored in this mode.
- **Hero** 420 points tall, so one shelf of cards is whole under it.
- **Gutters** are the safe area's: 64 points left and right, 36 top and
  bottom, replacing `PAGE_GUTTER` and `PAGE_TOP`. A "Screen edges" slider
  (0 to 7.5%) in Settings covers sets that do not overscan and those that
  overscan more.
- **Detail page**: buttons 48 points tall; the versions panel moves under
  the buttons; episodes are rows of full width.
- **Player**: transport buttons 56 points, seek bar 8 points thick, time
  labels in body size, the band 36 points up from the bottom edge.
- **Pointer**: the cursor hides after 3 seconds without movement on every
  screen, not only in the player.

### Focus model

One rule: **something is always focused, and the focus is always visible.**

- The focus is egui's own focus, so Tab, a screen reader and the arrows
  agree. The grid's separate keyboard selection (`card_focus`) goes away:
  the poster holds the focus itself, as its code already half does.
- The ring stays as the keyboard cue. In the ten-foot density the focused
  card also grows by 6% over 120 ms and the others in its row dim by 10%, so
  the eye finds it from a distance; the ring alone is too thin at 3 m on a
  bright poster.
- Each screen names a default: Home the hero's Resume button, a library its
  first poster, a detail page Play or Resume, Settings its first row, the
  player Play/Pause. The default takes the focus when the screen opens and
  when Back returns to a screen whose remembered control is gone.
- Each screen remembers its last focused control by id (`ctx.data`, keyed by
  the history entry) and Back restores it, so opening a title and coming
  back lands on the same poster. Each shelf remembers its own column.
- A scroll area follows the focus: the focused control is brought 80 points
  clear of the safe area's edges (`Response::scroll_to_me` with a margin),
  and a shelf pages sideways to it as it already does for Tab
  (`home.rs:631`).
- A dialog or menu traps the focus until it closes and returns it to the
  control that opened it.

### Navigation map

Keys: arrows (D-pad), Enter (select), Esc or Backspace (back). Game-pad and media-key mapping is
listed in the roadmap; the map is the same.

```
                 Left at a page's first column
        +-------------------------------------------+
        v                                           |
   +---------+   Right / Enter   +---------------------------------+
   |  Rail   | ----------------> |  Page (the screen's default)    |
   | Search  |                   |                                 |
   | Home    |   Home:  hero buttons                               |
   | library |            Down -> shelf 1 -> shelf 2 ...           |
   | library |            Left/Right within a shelf, wraps to rail |
   | ...     |   Library: chips row <-Up/Down-> poster grid        |
   | Settings|   Detail:  Back                                     |
   +---------+              Down -> Play row (Left/Right)          |
     Up/Down                Down -> season chips (Left/Right)      |
     within                 Down -> episodes (Up/Down)             |
                            Down -> cast (grid)                    |
                 Settings: rows Up/Down; Left/Right changes a      |
                           segmented choice or a slider            |
                 +---------------------------------+
```

- **Rail**: Up and Down move through its rows; Right or Enter goes to the
  page; Left does nothing. Esc on a top-level page moves the focus to the
  rail; Esc in the rail on Home offers Quit.
- **Home**: Down from the hero goes to the first shelf at the column last
  used there; Up from the first shelf returns to the hero. Left at a shelf's
  first card goes to the rail. Right at its last card stays. Enter opens the
  card; the play key plays it.
- **Library**: arrows move through the grid as now; Up from the first row
  goes to the chips; the grid asks for its next page when the focus nears
  the last row read, as the scroll position does now.
- **Detail**: the rows above are a column of groups. Left and Right move
  within a group, Up and Down between groups, to the nearest control by
  horizontal position. Left at the left edge goes to the rail.
- **Player**, controls hidden: Left and Right seek 10 seconds, Up and Down
  show the controls with the focus on Play/Pause, Enter plays or pauses,
  Esc leaves. Controls shown: the arrows move the focus along the transport
  row and up to the seek bar, where Left and Right seek and repeat faster
  while held; Enter activates; Esc or 3 idle seconds hides the controls and
  returns the arrows to seeking. Volume moves to the remote's volume keys
  and to `+` and `-`, so Up and Down are free.
- **Menus** (subtitles, audio, quality, the server switcher): Up and Down
  move, Enter chooses and closes, Esc or Left closes.
- **Search**: Enter on the field opens the system's on-screen keyboard where
  there is one; otherwise an on-screen letter grid, as Plex HTPC has. Down
  from the field goes to the results.

Implementation: egui already moves the focus with the arrow keys when a
focused widget does not claim them (`Memory::move_focus`), choosing the
nearest widget in that direction. That gives most of the map for nothing
once (a) every screen sets a default focus and (b) the screens stop reading
the arrows themselves where egui's answer is right. The exceptions that need
code are the rail's edge rule, a shelf's remembered column, the grid's rows
that are not laid out (it is virtualised, so the next row down may not exist
as a widget yet), and the player.

### What is implemented

The focus model and the navigation map are in `ui/tenfoot.rs` (the engine)
and `ui/tenfoot/nav.rs` (the rules, as pure functions with tests). It works
at both densities; the ten-foot density adds the "always focused" rule, the
rail on Escape and the distance ring.

How it differs from the sketch above:

- **Its own choice of direction, not egui's.** egui's `move_focus` picks by
  a 90-degree cone and distance with no memory and no edges, and cannot be
  asked for a candidate. The engine keeps its own list of the frame's
  focusable rectangles and moves egui's focus itself, so Tab, a screen reader
  and the arrows still agree on where the focus is. No screen lists its
  controls: the focus ring's functions (`controls::ring_when_focused`,
  `cards::focus_ring`) register whatever calls them.
- **Groups, where position is not enough.** A screen brackets controls with
  `tenfoot::enter`/`leave`: a shelf and a row of buttons are rows (Left and
  Right step in the order drawn, Right at the end stays), the episodes and
  the rail are columns, a menu, a dialog and the Watch Together panel are
  traps, and a shelf's pager arrows and the hero's dots are left to the
  pointer. The rail is entered sideways only, so Up from a page's top row
  never lands in it.
- **The grid keeps its selection.** The posters are virtualised, so the grid
  still moves a selection of its own; what changed is that the selection and
  egui's focus are now one thing (whichever moved last wins), a row out of
  view is scrolled to, the cards' ids no longer change as the grid scrolls,
  and the grid hands the focus to the engine at its edges.
- **Memory.** Each shelf, the seasons row and the player's button row
  remember their control; each history entry remembers its focus, and a
  library also remembers its poster by `ratingKey`, because coming back to a
  library reads its pages again.

| Design point | State |
|---|---|
| Focus ring sized for distance | Done: 3 points wide, 3 off the control, on a dark backing line; 4 on cards. |
| Default focus per screen | Done for Home, a library and a title's page. Settings and Sources take their first control. |
| Focus memory per screen, restored by Back | Done. |
| Shelf remembers its column | Done. |
| Scroll follows the focus inside the safe area | Done: 40 points clear of the scroll area's edge, more where the area runs under the overscan margin; a shelf arrives whole, title and captions included. |
| Menus and dialogs trap the focus and give it back | Done. "Left closes a menu" is not. |
| Rail edge rule; Esc on a top-level page goes to the rail | Done. Back as the app implements it today swaps between the last two screens, so "nowhere to go back to" is only true before the first navigation. Quit from the rail is not done. |
| Player: seek, show controls, OK, Back | Done, with the held-key seek steps. The transport buttons are 48 points, not 56; the seek bar's thickness and the time labels are unchanged. |
| Targets of 48 points | Chips, menu rows, option rows, segmented choices, switch rows and the player's buttons. Buttons (40 and 44), quiet buttons (32) and the rail's rows (32) keep their heights, which their callers lay out by; the mode's zoom draws them at 48 pixels or more on a 1080p screen. |
| Focused card grows, its row dims | Not done. |
| Search from a remote | The field is reachable (Up in the rail, or `/`); Enter runs the search and moves the focus to the first result. The results still move their own selection, apart from the focus engine, and there is no on-screen keyboard. |
| Game pad, media keys, CEC | Not done: anything that arrives as arrow keys, Enter and Escape works. |

## 6. Integrations in the interface

- **Sources.** The first-run choice, the Jellyfin address step and the
  password step are clear and consistent (`signin-1.png` to `signin-4.png`).
  In the first-run capture the Plex row is brighter than the Jellyfin row
  with the pointer nowhere near it (`first-run.png`), which reads as a
  selection. The cause was not traced. Both should rest the same, or the
  brighter one should hold the keyboard focus and show the ring.
- **Empty season (fixed).** A season whose answer lists no episodes drew the
  three pulsing loading rows for as long as the page was open, repainting 30
  times a second (`d1080-show2.png`; reproduced with a server that answered
  an empty list). `detail::Page` now records that the season in view
  answered empty (`detail.rs`, `season_empty`), says so in a line, and stops
  waiting.
- **Watch Together.** The button sits beside Play on every playable title.
  It opens a panel anchored to the button; in a ten-foot layout it should be
  a centred dialog. Not exercised here: it needs two clients.
- **Server switcher.** With one server it is a menu of one. Hide the chevron
  and make it a label until a second source exists.
- **Updates.** With no network the Updates section says "Could not reach
  GitHub" in the secondary grey under the version (`port1080-settings2.png`).
  That is the right weight for a start-up check; after "Check now" it should
  be the danger colour, since the person asked.
- **Player overlay** (from code and `docs/media/player.jpg`). The seven
  right-hand icons have tooltips but no labels and no grouping; audio,
  subtitles and quality are what people look for and are the same size as
  information and sleep. Give subtitles and audio one "Audio & subtitles"
  button, as Infuse and the Apple TV app do, and move speed and information
  into the settings menu. The hardware-decoding badge ("HW") in
  the top right is diagnostic and belongs in the information panel.

## Roadmap

**Next (small, each a single change)**

1. Call `chrome::controls` last, so Tab starts in the page (2.2).
2. Scroll areas reach the window's edges (2.5).
3. Focus the main action when a page opens (2.3).
4. Apply `layout::gutters` to the central panel (1.4).
5. "Interface size" in Settings, stored, applied with `set_zoom_factor` (4).
6. Shelf titles without the server's name for a single source (3).

**Then (the compact and wide ends)**

7. Compact rail under 1100 points (1.3).
8. Settings centred or two-column from `Class::Wide`; five background tiles
   a row (1.5).
9. Fade under the Back row; the floating scroll bar on detail pages (3, 2.8).
10. Card sizes by width class (1.7); two episode columns when wide (1.5).
11. A disabled look (2.7).

**Ten-foot mode, in order**

12. `Density` in settings, `--tv`, F10; zoom from `ten_foot_zoom`; full
    screen; no window chrome; safe-area gutters.
13. Default focus and focus memory per screen; the grid's selection merged
    into egui's focus. **Done** (section 5, "What is implemented").
14. Arrow navigation on Home, detail and Settings; the rail's edge rule.
    **Done.**
15. The player's D-pad model and larger transport. **Done**, bar the seek
    bar's thickness.
16. Focused-card growth; the pointer hides when idle everywhere.
17. Game pad (gilrs) and media keys; an on-screen keyboard for Search.
18. The first-full-screen offer; a "Screen edges" slider.

## Changes for files held by another stream

These were not made because `ui/app.rs` and `ui/app/*.rs` were being edited
elsewhere. All six have since been made; notes on how they differ from the
plan below:

- The gutters are a child `Ui` of the central panel (`app/layout.rs`,
  `page_rect`), not an `egui::Margin`, which is `i8` in egui 0.36 and so is
  the scroll areas' `content_margin`; a wheel over a gutter is handed to the
  page's scroll area (`forward_gutter_wheel`) instead of every page padding
  its own content.
- Focus on open is requested by the shell when a page was entered with Enter
  or Space and taken by the first `overlay::primary` button drawn (the
  hero's and a detail page's Play or Resume), so no page asks for it itself.
- The interface size steps through 80% to 200%; the zoom keys step the same
  stored value rather than egui's own factor.

1. **Tab order** (`ui/app.rs`): move the `crate::ui::chrome::controls(...)`
   call at line 481 to just before
   `crate::ui::controls::ring_the_rest(root.ctx())` at line 633, computing
   `near_top` and `fullscreen` where they are now. The early returns for the
   player and the hand-off screen need the call too, before they return.
2. **Content cap** (`ui/app.rs:621-627`): replace the two
   `theme::PAGE_GUTTER as i8` margins with
   `let [left, right] = theme::layout::gutters(panel_width, theme::PAGE_GUTTER);`
   where `panel_width` is what the rail leaves of the window
   (as `i16`/`f32` margins; `i8` cannot hold a gutter over 127), and pass the
   same content width to `grid::content_width`'s callers in
   `ui/app/browse.rs`.
3. **Wheel in the gutters** (`ui/app.rs:621-627` and each page): set the
   panel's left and right margin to 0 and have each page's `ScrollArea` wrap
   an `egui::Frame` with the gutters as its inner margin.
4. **Settings column** (`ui/app/settings.rs:28`): from
   `theme::layout::Class::Wide`, centre the 720-point column in the page.
5. **Interface size** (`ui/app/settings.rs`, `ui/app.rs`): a segmented row
   (90%, 100%, 110%, 125%, 150%) writing a new `Settings::zoom`, and
   `root.ctx().set_zoom_factor(self.settings.zoom)` at the top of the frame.
6. **Focus on open** (`ui/app.rs`, `go`): record that the page was opened by
   key, and have `detail::head` and `hero::block` call `request_focus` on
   their primary button's response on the first frame.
