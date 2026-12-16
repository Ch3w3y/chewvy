# Keyboard shortcuts

Every key Chewvy answers, by screen. The keys come from
`crates/plex-app/src/ui/app.rs` (browsing),
`crates/plex-app/src/ui/tenfoot.rs` (moving the focus with the arrows) and
`crates/plex-app/src/ui/player/mod.rs` (the player).

A remote or a game pad that sends arrow keys, Enter and Escape or Backspace
drives everything below: its D-pad is the arrow keys, OK is Enter and Back is
Escape.

## Every screen

| Key | Action |
|---|---|
| F11 | Enter or leave full screen |
| F10 | Switch between the Desktop and TV layouts (remembered) |
| Tab, Shift+Tab | Move the keyboard focus to the next or the previous control. A ring shows where it is. |
| Arrow keys | Move the keyboard focus to the control in that direction. See "Moving with the arrows". |
| Home, End | The first or the last control of the row or the list the focus is in |
| Page Up, Page Down | Five controls up or down a list; in a library, one screenful of posters |
| Enter, Space | Press the focused control |
| Ctrl + `+`, Ctrl + `-` | Make the whole interface larger or smaller, through the sizes Settings > Interface offers |
| Ctrl + 0 | Back to the normal size (100%) |

The interface size is remembered: it is the Interface size row in Settings,
on top of the system's own scale. `--tv` or `CHEWVY_LAYOUT=tv` starts one run
in the TV layout without changing the stored choice.
Space presses a control only while browsing. In the player it plays or pauses.

## Browsing

| Key | Action |
|---|---|
| Esc, Alt+Left | Go back. The focus returns to the control the screen was left on. |
| Backspace | Go back, unless a text field has the focus |
| `/`, Ctrl+K | Go to the search field |
| Enter | Open the focused poster or card. In the search field, run the search and leave the field. |

## Moving with the arrows

The arrows go to the nearest control in the direction pressed, with these
rules on top:

| Where | What the arrows do |
|---|---|
| Sidebar | Up and Down move through its rows and stop at both ends. Right goes to the page, to the control it was left on. Left does nothing. |
| Any page | Left from the page's first column goes to the sidebar, to the row of the screen on show. |
| Home | Left and Right move along a shelf, which scrolls with the focus; Right at the last card stays. Up and Down move between the featured title's buttons and the shelves, and each shelf is entered at the card it was left on. |
| Library | Arrows move between posters, and the grid scrolls to the row. Up from the first row goes to the Sort and Unwatched chips. Home and End go to the first and the last poster. |
| A title's page | Left and Right move along the Play buttons and along the seasons. Up and Down move between the buttons, the seasons, the episodes and the cast. |
| A menu or a dialog | Up and Down move through it, and the focus stays inside until it closes. A menu opens on the choice in effect. |
| A slider | Left and Right change its value; Up and Down leave it. |
| A text field | Left and Right move the caret; Up and Down leave the field. |

A page opened from the keyboard starts with the focus on its main action:
Resume or Play on Home and on a title's page, the first poster in a library.

In the search results and at a desk, Left at a library's first column moves
to the end of the row above.

## The television layout

In the television layout (see `docs/UI_REVIEW.md`, section 5) the same keys
apply, and:

| Key | Action |
|---|---|
| Arrow keys | Something always has the focus: with nothing focused, the screen's main action takes it. |
| Left, at a library's first column | Go to the sidebar |
| Esc, on a screen with nowhere to go back to | Move the focus to the sidebar |

The focus ring is wider there and backed by a dark line, so it shows on
bright artwork from across a room.

## Player

| Key | Action |
|---|---|
| Space, K | Play or pause |
| Left, J | Seek back 10 seconds |
| Right, L | Seek forward 10 seconds |
| Up, Down | Volume up or down by 5 |
| `+`, `-` | Volume up or down by 5 |
| M | Mute |
| F | Enter or leave full screen |
| C | Next subtitle track |
| A | Next audio track |
| `[`, `]` | Slower, faster. Not available while you watch together. |
| S | Skip the intro or the credits, when the title has a marker |
| N | Next episode |
| I | Show or hide playback information |
| Esc, Backspace, Back, the mouse's back button | Close the open menu or the information sheet. Otherwise leave full screen; out of full screen, leave the player. |

Any key shows the controls; they hide again after three seconds.

### The player in the television layout

A remote has only the arrows, OK and Back, so there the arrows do more:

| Key | Controls hidden, or the focus on none of them | The focus on a control |
|---|---|---|
| Left, Right | Seek back or forward 10 seconds | Move along the row of buttons. On the seek bar: seek 10 seconds, then 30 and 60 while the key is held. On the volume: quieter or louder. |
| Up, Down | Show the controls with the focus on Play/Pause | Move between the row of buttons, the seek bar and the Back button |
| Enter | Play or pause | Press the focused control |
| Esc, Backspace, Back | Close the open menu or the information sheet; otherwise leave the player | Close the open menu; otherwise let go of the controls, so the arrows seek again |

In a menu Up and Down move through its rows, Enter chooses, and Esc closes
it and returns the focus to the button that opened it. The volume is on `+`
and `-` there, since Up and Down are the focus's. Esc never leaves full
screen in this layout, which is full screen by design.

## The HDR window

The HDR window is mpv's own window, so its keys are mpv's. Chewvy adds these:

| Key | Action |
|---|---|
| N, Enter, `>` | Next episode |

**Settings > HDR & Dolby Vision > Start full screen** opens the HDR window
full screen. F toggles full screen there.
