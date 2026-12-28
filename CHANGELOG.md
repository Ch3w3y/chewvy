# Changelog

All notable changes to Chewvy are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.0] - 2026-12-28

### Fixed

- A menu row chosen with Enter closes its menu and leaves the focus on the
  screen it opened, instead of staying up over it.
- A library's keyboard selection no longer pulls the focus back from a chip
  or the sidebar, moving it past the last visible row scrolls the grid to it,
  and Down from the last full row reaches a shorter last row.
- Home's featured title holds still while one of its buttons has the keyboard
  focus, so Enter acts on the title that was showing.
- The season showing on a show's page keeps the keyboard focus when it is
  chosen, and season chips, episode rows, cast and the links above a title
  show the focus ring on themselves.
- Tab now starts in the page instead of on the window's minimise button, and
  a page opened with Enter puts the focus on its Play or Resume button.
- The mouse wheel scrolls the page over its side gutters too, where it did
  nothing before.
- On very wide windows (21:9, 32:9) the page's content stops at 2400 points
  wide and stays centred, and Settings and Sources centre their column from
  1800 points.

- Windows: a PC without the Vulkan runtime (a virtual machine, a Remote
  Desktop session, an old integrated GPU) no longer fails to start with only
  the Windows loader's "vulkan-1.dll was not found". `libmpv-2.dll` is now
  loaded at run time, from Chewvy's own folder and System32 only (never the
  current directory or `PATH`), and when it cannot be Chewvy says why in its
  own dialog, naming the missing driver component and the Windows error, and
  exits. This also covers silent in-app updates, which skip the installer's
  Vulkan check. The libmpv client API is checked at start on every platform.
- Playback no longer freezes the window while mpv is busy (a network stall, a
  seek, a decoder or audio device starting): the player's state is observed
  and its controls are sent without waiting. A minimised window no longer
  ends playback with "video output failed", and an item's mpv core is fully
  shut down before the next one opens.
- Closing the window stops playback first, so mpv's renderer is released
  before the window's OpenGL context (a crash or hang on exit on Windows). A
  minimised window no longer paints and presents in a busy loop, and the app
  window repaints at most ten times a second while the HDR window plays.
- A graphics driver reset or a failing present no longer closes Chewvy
  silently: the window retries, recreates its surface once, and otherwise
  says what happened before it closes. The window prefers a
  hardware-accelerated OpenGL configuration, asks for a robust context, and
  `chewvy.exe` asks hybrid-graphics laptops for the discrete GPU.
- Diagnostics: the Windows build no longer opens a console window (its
  command-line modes attach to the terminal they were started from); logs also
  go to a redacted, size-capped, rotated file, and a crash leaves a report with
  a backtrace (and a dialog on Windows). A background worker that panics is
  restarted, and the window says so when it cannot be.
- Updates: leftover files are tidied off the start path, the silent installer
  is stopped after 10 minutes, and a second update in one session no longer
  fails on the first one's `.old` files.
- Windows: sign-ins are kept in Windows Credential Manager instead of a
  plaintext file; tokens saved by earlier versions move there on first start.
  The Sources screen now says where tokens really are on each platform,
  including when that is an unencrypted file (macOS, or no keyring on Linux).
- Token files are written atomically, and a damaged one is set aside
  (`.corrupt-<time>`) instead of making every later sign-in fail.
- The next episode, a quality switch or a move to or from the HDR window no
  longer freezes the window for up to two seconds while the previous item's
  player shuts down: the black loading screen stays up and the item opens
  as soon as the old player is gone.
- A background worker restarted after a crash no longer sends you back to
  Home or the sign-in choice; the screen you are on stays, and the playing
  item keeps reporting its position.
- With Progress sync on, Plex items now report their position while they
  play and when they stop; before, only Jellyfin positions reached the
  server, and a Plex item's stop named the position it started at.
  Closing the window during playback reports the last position and ends the
  server's stream session.
- A title's page no longer leaves a screen of empty space under its buttons:
  Seasons and Cast start right below them. A season with no episodes says so
  instead of showing loading rows for ever.
- Home in a short window: the featured title gives way so the first shelf
  shows, and its summary shortens rather than running into the shelf.
- "Use as background" and "Show all cast" stay readable over bright artwork.

### Changed

- An episode's summary uses the width a wide window has, up to a comfortable
  reading width, instead of two short lines.
- `docs/UI_REVIEW.md` reviews the interface across window sizes, scale
  factors and aspect ratios and proposes a television layout;
  `ui/theme/layout.rs` holds the layout tokens it is built on.
  `docs/KEYBOARD.md` lists Tab, Enter and the interface-size keys.
- Settings > Playback has a Video quality choice (Low, Balanced, High). The
  new default, Balanced, drops mpv's high-quality profile and its
  high-precision passes, which took up to a few hundred MiB of graphics
  memory at 4K; High keeps it. Decoding is now Auto, Hardware copy-back or
  Software, and the earlier on/off switch carries over. Fewer spare decoder
  frames, a smaller artwork budget and narrower artwork fetches also cut
  graphics memory use.
- Windows installer: every install, including the silent one the in-app
  updater runs, notes in `%LOCALAPPDATA%\chewvy\logs\installer.log` whether
  the Vulkan loader (`vulkan-1.dll`) was found; only an interactive install
  shows the warning dialog. The zip now carries a `README.txt` with the
  requirements and where settings and logs are kept.
- Windows: the HDR window asks mpv for Direct3D 11 by name (`gpu-api=d3d11`)
  instead of relying on mpv's default order, which keeps HDR output and
  zero-copy `d3d11va` decoding in that window.

### Added

- The arrow keys (a remote's D-pad) move the keyboard focus on every screen:
  along a Home shelf and between shelves, each shelf keeping the card it was
  left on; between a library's chips and its posters; through a detail
  page's buttons, seasons, episodes and cast; through Settings, menus and
  dialogs; and Left from a page's first column to the sidebar, Right back to
  where the page was left. Home, End, Page Up and Page Down move through a
  shelf, a list or a grid. The focused control is scrolled into view.
- A page opened from the keyboard starts with the focus on its main action
  (Resume on Home, Play on a title, the first poster in a library), and Back
  returns the focus to the control the screen was left on, the poster a
  title was opened from included.
- The television layout's focus: one control always holds it, Escape on a
  top-level screen moves it to the sidebar, and the ring is wider and backed
  by a dark line so it reads on bright artwork from across a room. In its
  player the arrows seek and bring up the controls, then move through them;
  OK plays and pauses; Back closes a menu, then lets go of the controls,
  then leaves. On the seek bar Left and Right seek, further the longer the
  key is held.
- `+` and `-` change the volume in the player; Backspace, a keyboard's or
  remote's Back key and the mouse's back button leave it as Escape does.
- Settings > Interface: an Interface size (80% to 200% of the system's own
  scale, remembered; Ctrl + plus, Ctrl + minus and Ctrl + 0 step the same
  setting) and a Layout choice, Desktop or TV. The TV layout draws the screen
  1280x720 points whatever the television's pixels and scale, keeps text and
  controls inside a 5% overscan-safe margin, goes full screen without window
  buttons (Quit is in Settings) and uses the icon rail. F10 switches layouts
  on any screen; `--tv` or `CHEWVY_LAYOUT=tv|desktop` picks one for a run
  without storing it. Going full screen on an unscaled 4K display offers the
  TV layout once.
- Below 1100 points wide the sidebar is a strip of icons (Search, Home, one
  menu per server, Settings) with a button that widens it back.

- A Windows CI job (GitHub-hosted) runs clippy and the unit and integration
  tests on Windows itself, so Credential Manager, the log folders, the
  updater and the theme reader are exercised there, not only type-checked.
- The manual Windows smoke test (`packaging/windows/smoke.ps1`) also checks
  that `chewvy.exe` opens no console window, that it writes its log, and that
  its window survives minimise and restore and closes cleanly.
- Windows, experimental: `CHEWVY_GL=angle` draws the main window through
  ANGLE (OpenGL ES over Direct3D 11) when `libEGL.dll` and `libGLESv2.dll`
  are placed next to `chewvy.exe`, so AMD and Intel GPUs can hand decoded
  frames to the picture without a copy. ANGLE is not shipped; without it, or
  if it fails, the window uses OpenGL (WGL) as before.
  `docs/HARDWARE_DECODE.md` section g also records, from mpv's source, that
  the Auto decoding choice already keeps hardware decoding on every Windows
  GPU (`nvdec` on NVIDIA, `d3d11va-copy` on AMD and Intel).

## [0.5.0] - 2026-12-28

### Fixed

- Dragging the window no longer triggers a full redraw for every change of
  position. On Windows the last frame moves with the window during a drag.
  Video catches up when you stop moving or release the mouse.
- Closing Chewvy during playback now stops the player before releasing the
  graphics context and queues the final playback report. Pending artwork
  downloads no longer delay closing the window.

## [0.4.0] - 2026-11-15

### Added

- Backgrounds. Settings > Background picks the photograph behind the glass:
  Aurora, six genres (fantasy, science fiction, epic, horror, western,
  adventure), Christmas, Halloween and the four seasons, or Automatic, which
  follows the date and the hemisphere you live in. Each theme has two freely
  licensed photographs that take turns; About credits every one. With "Use
  art from my libraries" on, a theme shows backdrops from your own servers
  instead, chosen from well-rated films known for their photography (Die
  Hard counts as Christmas). "Use as background" on a film's or show's page
  pins its art until you unpin it. Backgrounds cross-fade, and each is dimmed
  only as far as the text over it needs.
- A new app icon and logo, the reel mark, with sharp small sizes for the
  Linux panel and taskbar.
- Home says what to do when no source has anything to show yet, with a link
  to Manage sources.
- Enter in the sidebar's search field opens the search page.

### Changed

- The interface is neutral smoked glass: grey and black only, with the
  colour coming from the photograph behind it.
- Every button, switch, field and menu is drawn by the app itself, with a
  visible keyboard focus ring and hover and press states; the icons are one
  sharp set at every size.
- Jellyfin artwork matches Plex's: film and show cards show the 2:3 poster
  rather than a cropped landscape card, episodes and seasons on poster shelves
  show their show's poster, an episode's page takes its show's backdrop and
  logo, and cast members have photos.
- Long titles in the library and search wrap in balanced lines instead of
  leaving a word alone on a line.
- The window can no longer be made smaller than 960x560, where the layout
  stops fitting.

### Fixed

- The Jellyfin password field no longer runs past its card in a narrow
  window.
- The first start no longer jumps when the sign-in card appears.

## [0.3.0] - 2026-11-14

### Added

- Updates from inside the app. Chewvy checks GitHub for a newer published
  release when it starts (Settings > Updates turns this off, and has "Check
  now"). A notice says when one is out; clicking it opens the update prompt,
  where "Update now" downloads the package this copy was installed from,
  refuses it unless it matches the release's `SHA256SUMS`, and installs it,
  showing the progress of each. "Restart now" then reopens Chewvy in the new
  version. This works for the AppImage, the Windows installer and zip, and
  the macOS app (the macOS one has not been tried yet); a copy built from
  source or installed by a package manager is told a release is out and
  where to get it. The notice also shows before any server is added.
- F11 enters and leaves full screen on every screen.

### Changed

- Home's cards and hero have separate targets: the show's name opens the
  show, the episode's name opens the episode, and the play button over the
  art plays or resumes it. A Continue Watching card's art still resumes it.
  A wide card's second line now names the episode.

### Fixed

- Starting the next episode, changing quality, switching to or from the HDR
  window, or leaving the player no longer drops the window out of full
  screen. While browsing in full screen, the window's middle button leaves it.

## [0.2.0] - 2026-11-14

### Added

- Watch together for Jellyfin items: a "Watch together" button on an item's
  page starts a SyncPlay group or joins one the server lists. In a group,
  play, pause and seek from anyone move everyone; the player waits for a
  member whose connection stalls, and someone joining mid-title starts where
  the group is. The player shows the group's members and state, and Leave
  gives back the usual controls and playback speed.
- Watch together for Plex films and episodes, through Plex's Watch Together
  service. "Watch together" on the title's page starts a room and invites
  people from the account's Home and friends; rooms for the title are listed
  there to join, and while the account is in any room a "Watch together"
  entry under the Plex server's libraries lists them all. Play, pause and
  seek move everyone, here and in Plex's web app. The player shows who is in
  the room and who is ready, and its room panel invites more people; Leave
  keeps playing alone and keeps the room on the list, and Remove takes it
  off. Joining a room whose title is on another of the account's servers
  connects to that server first. The HDR window follows a room as this
  window does, and a pause or seek made with its own keys moves everyone.
  Plex does not check that the people invited can reach the server.

### Fixed

- A request to Plex or to a Jellyfin server could fail once with "could not
  be reached" when it left on a connection the server had just closed for
  being idle. Such a request is now sent once more on a new connection.

## [0.1.4] - 2026-11-13

### Added

- An episode's page links to its show and its season, and a season's page to
  its show, above the title.
- In the HDR window, N (or Enter, or >) plays the next episode, and the
  up-next line is shown over the picture there.
- Jellyfin shows play on into the next episode, as Plex shows do, and from
  the last episode of a season into the first of the next.

### Fixed

- A Plex sign-in was asked for again at every start: the account's token was
  stored but could not be found again. A sign-in made with this version is
  kept; one made with an earlier version has to be made once more.
- "Open plex.tv/link" did nothing on Windows and macOS. It now opens the
  system's default browser on every platform.
- With the HDR window covering Chewvy's own window, the next episode did not
  start by itself, and the watched position stopped reaching the server,
  until Chewvy's window was shown again.

## [0.1.3] - 2026-11-12

### Added

- The first start asks whether to add a Plex account or a Jellyfin server,
  instead of going straight to a Plex sign-in code. A Jellyfin server on its
  own is enough to use the app.
- A source switcher at the top of the sidebar: every Plex and Jellyfin server,
  switching between a Plex account's servers, and adding a source.
- Sources can add a Plex account as well as a Jellyfin server.
- Search covers Jellyfin servers as well as the Plex server.
- The Plex and Jellyfin marks identify each source on the first-start screen,
  the switcher, Sources and the home cards, in place of lettered squares.

### Changed

- Signing out of Plex no longer starts a new Plex sign-in by itself, and a
  Plex sign-in code can be left with Back.

### Fixed

- The hero and the detail page named the connected Plex server, with the
  Plex mark, for an item that came from a Jellyfin server.
- The Sources screen scrolls, and Settings and Sources show a scroll bar when
  they are taller than the window.
- The AppImage crashed at start in an X11 session, including under Xwayland,
  on systems whose libxkbcommon is a different version from the bundled one.
  Its X11 companion library is now bundled with it.

## [0.1.2] - 2026-11-12

### Added

- An experimental macOS disk image for Apple Silicon (macOS 15 or newer),
  built on a GitHub-hosted runner. It has not been run on a physical Mac.

### Changed

- The Plex test fixtures hold invented titles, people and identifiers.

## [0.1.1] - 2026-11-12

### Fixed

- The AppImage failed to start on systems without `libjack.so.0`, which
  includes a default Ubuntu 24.04 desktop. The library is now bundled.

## [0.1.0] - 2026-11-12

First public version.

### Added

- Plex account sign-in with a `plex.tv/link` code, server discovery and
  connection over local, remote and relay addresses.
- Jellyfin servers as a second kind of source: LAN discovery, Quick Connect
  and password sign-in, any number of servers.
- Home screen with Continue Watching and recently added shelves, library
  grids, film and show detail pages with seasons, episodes and cast, and
  search across sources.
- Playback through libmpv inside the app window, with hardware decoding,
  audio and subtitle track selection, playback speed, skip markers and next
  episode.
- Older formats measured and played directly: MPEG-2, MPEG-4 part 2 and VP8
  video; transport streams, program streams, AVI and MOV; MP2, DTS core,
  TrueHD, 24-bit PCM and ALAC audio.
- Quality menu for both kinds of source: Direct Play, Direct Stream and
  server transcode presets.
- Automatic fallback: an item mpv cannot play reopens as a server remux, then
  as a transcode.
- A separate HDR window for HDR10, HLG, HDR10+ and Dolby Vision.
- Watch progress reporting for both kinds of source, with a switch to turn it
  off.
- Token storage in the system keyring on Linux.
- Packages: Linux AppImage with a per-user `install.sh`, Windows installer
  and portable zip. A macOS DMG script exists but no build has been produced.

### Known limitations

- Windows has not been run on a real GPU; macOS has not been built.
- The fallback to a server stream has not been run against a real Plex Media
  Server.
- One Plex account at a time.
