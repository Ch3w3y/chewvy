//! The embedded player engine: libmpv renders straight into the app window.
//!
//! One item plays at a time. Its mpv core lives on the UI thread (the thread
//! that owns the window's GL context), in a thread-local slot, so both the UI
//! code that drives the controls and the window host that paints each frame can
//! reach it without locks or channels.
//!
//! Each window frame the host calls [`render_behind`] after clearing and before
//! egui paints: mpv draws the video (with its own letterboxing) into the
//! window's default framebuffer, then egui paints the controls on top. Nothing
//! is read back: the frame stays on the GPU that owns the window, so hardware
//! decoding and GPU scaling/tone-mapping apply.
//!
//! The UI thread never waits on mpv's core while an item plays: the properties
//! the controls show are observed and arrive as events drained without
//! blocking each frame ([`Player::tick`]), and the controls are sent as async
//! requests. A core busy with a network stall, a seek or a decoder start would
//! otherwise freeze the window for as long as it is busy.

pub mod hdr;
mod memory;
pub mod options;
pub mod prefs;
pub mod profile;
pub mod quality;
pub mod request;
mod state;

mod teardown;

pub use state::{
    clock, codec_name, marker_at, ChapterMark, MarkerKind, MarkerSpan, MediaFacts, NextUp,
    Snapshot, SubFile, Track, TrackKind,
};

use std::cell::RefCell;
use std::time::{Duration, Instant};

use plex_core::secret::SecretString;
use plex_player::events::EndReason;
use plex_player::link::PlayerLink as _;
use plex_player::mpv_link::{ClientEvent, FfiPlayer};
use plex_player::render_link::{GlFbo, RenderApi, RenderContext, RenderOptions};
use winit::raw_window_handle::RawDisplayHandle;

use crate::gl::GlutinResolver;
use crate::together::follow::Request;
use hdr::Output;
use state::Props;
use teardown::{StartQueue, Teardowns};

/// Everything the UI needs to open one item.
pub struct PlayRequest {
    /// The URL libmpv loads. Carries no token.
    pub source: String,
    /// The header line that authorises this URL — `X-Plex-Token` for a Plex
    /// server, `MediaBrowser` for a Jellyfin one (never logged).
    pub header: SecretString,
    /// The item's server key, for the next-episode hand-off and progress.
    pub rating_key: String,
    /// Main title: the movie, or the show for an episode.
    pub title: String,
    /// Second line: "S4 E2 · Blue Rafter" for an episode, the year for a movie.
    pub subtitle: Option<String>,
    /// Seconds to open at (the item's `viewOffset`).
    pub start: Option<f64>,
    /// Intro/credits ranges the server reported.
    pub markers: Vec<MarkerSpan>,
    /// Chapter starts and thumbnail paths the server reported.
    pub chapters: Vec<ChapterMark>,
    /// The episode that follows this one, when there is one.
    pub next: Option<NextUp>,
    /// What the server says about the file (for the info sheet).
    pub media: MediaFacts,
    /// Index into [`quality::QUALITIES`] this was opened at.
    pub quality: usize,
    /// The server stream session, for Direct Stream and transcodes.
    pub session: Option<String>,
    /// The item's full length in seconds: a stream's playlist grows while
    /// the server works, so mpv's own duration is short until it finishes.
    pub duration: Option<f64>,
    /// Where in the item a stream's own clock starts: the server restarts
    /// timestamps at the offset it was asked for. Zero for Direct Play.
    pub origin: f64,
    /// Whose remembered audio/subtitle languages apply: the show for an
    /// episode, the item itself otherwise.
    pub title_key: String,
    /// Sidecar subtitle files to load with the item.
    pub sidecars: Vec<SubFile>,
    /// The app chose this quality itself, after the one before it failed.
    pub fell_back: bool,
}

/// How a finished item ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// The user stopped it.
    Stopped,
    /// It played to the end.
    Finished,
    /// mpv could not open or decode what the server sent (user-safe text, no
    /// URL): another delivery of the same item may still play.
    Unplayable(String),
    /// The picture could not be drawn here (user-safe text); no other
    /// delivery changes that.
    Failed(String),
}

/// Whether mpv has been given the item's source yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadState {
    /// Not yet. `vo=libmpv` refuses a file that opens before a render context
    /// exists ("No render context set" → `MPV_ERROR_NOTHING_TO_PLAY`), which a
    /// fast local source hits every time and a slow network one usually misses.
    Pending,
    /// `loadfile` has been issued for this item.
    Loading,
}

impl LoadState {
    /// The one legal step: hand over the source once - and only once - the
    /// render context exists. `true` means `loadfile` should be issued now.
    fn load_if_rendered(&mut self, render_ready: bool) -> bool {
        if *self == Self::Pending && render_ready {
            *self = Self::Loading;
            true
        } else {
            false
        }
    }
}

/// One playing item.
pub struct Player {
    /// Created on the first window frame, on the GL thread. Declared before
    /// `mpv` so that even a plain drop frees it first, as `render.h:122-123`
    /// requires ([`Player::teardown`] makes the order explicit).
    render: Option<RenderContext>,
    mpv: FfiPlayer,
    /// The latest value of every property in [`state::OBSERVED`].
    props: Props,
    /// The source waits in the request until [`LoadState::Loading`].
    load: LoadState,
    repaint: egui::Context,
    request: PlayRequest,
    ended: Option<Ended>,
    /// A key in the HDR window asked for the next episode.
    next_asked: bool,
    snapshot: Snapshot,
    slow_poll: Option<Instant>,
    restart: Option<f64>,
    /// The remembered track languages have been applied to this item.
    tracks_applied: bool,
    /// mpv's `hwdec-current` has been logged once for this item.
    hwdec_logged: bool,
    /// Slow polls in a row that found a stream of the file dropped.
    undecoded_polls: u8,
    /// When the source went to mpv, until it reaches a first position.
    loading_since: Option<Instant>,
    /// Where the picture is presented.
    output: Output,
    /// While watching together: the person's own play, pause and seek, held
    /// as requests for the group instead of acting here.
    group: Option<Vec<Request>>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Player>> = const { RefCell::new(None) };
    /// Cores of stopped items still being destroyed off this thread.
    static TEARDOWNS: RefCell<Teardowns> = const { RefCell::new(Teardowns::new()) };
    /// The next item, while an earlier core is still being destroyed.
    static QUEUED: RefCell<StartQueue<QueuedStart>> = const { RefCell::new(StartQueue::new()) };
}

/// Reply token for requests whose outcome only matters for the log.
const TOKEN_ANY: u64 = 0;

/// Reply token for the item's `loadfile`: its failure ends the item.
const TOKEN_LOADFILE: u64 = 1;

/// How long a new item is held back for the previous item's core to finish
/// shutting down, checked on later frames (the UI thread never waits for it).
/// Two cores at once double the decoder, audio-device and VRAM load and can
/// fight over the audio device; a core stuck on a dead stream for longer than
/// this is left to finish on its own.
const TEARDOWN_WAIT: Duration = Duration::from_secs(2);

/// How often a queued start looks again for the previous core to be gone.
const TEARDOWN_POLL: Duration = Duration::from_millis(50);

/// How often the slower-changing properties (tracks, video info) are re-read.
const SLOW_POLL: Duration = Duration::from_millis(500);

/// Slow polls that must find the same stream dropped before the item is given
/// up on.
const UNDECODED_POLLS: u8 = 2;

/// How long a source may take to reach its first position. mpv waits out a
/// server whose stream never produces a segment for minutes, a network timeout
/// per segment, without ever reporting an error.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// What [`start`] did with the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Opening {
    /// The item's core is open and [`is_active`] is true.
    Opened,
    /// An earlier item's core is still shutting down: the item opens on a
    /// later frame, when [`open_queued`] reports it. The window shows its
    /// loading screen meanwhile.
    Queued,
}

/// A start held in [`QUEUED`] until the previous core is gone.
struct QueuedStart {
    request: PlayRequest,
    video: options::Video,
    output: Output,
    repaint: egui::Context,
}

/// Start playing `request`, replacing whatever was playing; `video` is the
/// Settings choice of decoding and picture quality ([`options::Video`]), and
/// `output` says whether the picture is drawn here or in the HDR window.
///
/// Never waits for the previous item's core: when one is still being
/// destroyed the start is queued ([`Opening::Queued`]) and opened by
/// [`open_queued`] on a later frame, once that core is gone or
/// [`TEARDOWN_WAIT`] has passed.
///
/// # Errors
///
/// User-safe text when libmpv cannot be created or refuses an option.
pub fn start(
    request: PlayRequest,
    video: options::Video,
    output: Output,
    repaint: &egui::Context,
) -> Result<Opening, String> {
    stop();
    let queued = QueuedStart {
        request,
        video,
        output,
        repaint: repaint.clone(),
    };
    QUEUED.with(|q| q.borrow_mut().hold(queued, Instant::now()));
    Ok(match open_queued() {
        Some(opened) => opened.map(|()| Opening::Opened)?,
        None => Opening::Queued,
    })
}

/// Open the queued start once it may: `None` while there is none or it is
/// still waiting for an earlier core, else whether it opened. Call it every
/// frame; while it waits it asks the window for the next frame itself.
///
/// # Errors
///
/// As [`start`].
pub fn open_queued() -> Option<Result<(), String>> {
    let pending = TEARDOWNS.with(|t| t.borrow_mut().poll());
    let ready = QUEUED.with(|q| {
        let mut queue = q.borrow_mut();
        let ready = queue.take_ready(pending, Instant::now(), TEARDOWN_WAIT);
        if ready.is_none() {
            if let Some(waiting) = queue.peek() {
                waiting.repaint.request_repaint_after(TEARDOWN_POLL);
            }
        }
        ready
    });
    let (queued, waited_out) = ready?;
    if waited_out {
        log::warn!(
            "{pending} mpv core(s) still shutting down after {} ms; opening the next item anyway",
            TEARDOWN_WAIT.as_millis()
        );
    }
    let QueuedStart {
        request,
        video,
        output,
        repaint,
    } = queued;
    let opened = Player::open(request, video, output, &repaint).map(|player| {
        ACTIVE.with(|slot| *slot.borrow_mut() = Some(player));
    });
    repaint.request_repaint();
    Some(opened)
}

/// Run `f` against the start waiting in the queue, if one is.
pub fn queued<R>(f: impl FnOnce(&PlayRequest) -> R) -> Option<R> {
    QUEUED.with(|q| q.borrow().peek().map(|queued| f(&queued.request)))
}

/// Stop and drop the playing item, and any start still queued (no-op when
/// nothing plays).
///
/// The render context is freed here, so the window's GL context must be
/// current; the core is destroyed on a background thread.
pub fn stop() {
    if let Some(dropped) = QUEUED.with(|q| q.borrow_mut().clear()) {
        log::debug!(
            "player: a queued start was dropped before it opened ({})",
            dropped.request.rating_key
        );
    }
    // Taken out first, so the slot is not borrowed while the core goes.
    let player = ACTIVE.with(|slot| slot.borrow_mut().take());
    if let Some(player) = player {
        let core = player.teardown();
        TEARDOWNS.with(|t| t.borrow_mut().push(core));
    }
}

/// Stop playback and wait up to `wait` for every mpv core to be destroyed.
///
/// For app exit: call it with the window's GL context still current, before
/// that context goes, so the render context is freed while it can be and the
/// process does not exit in the middle of libmpv's own shutdown. This is the
/// one place the UI thread waits on a core, and only for `wait`.
pub fn shutdown(wait: Duration) {
    stop();
    let pending = TEARDOWNS.with(|t| t.borrow_mut().wait(wait));
    if pending > 0 {
        log::warn!(
            "{pending} mpv core(s) still shutting down after {} ms; exiting anyway",
            wait.as_millis()
        );
    }
}

/// `true` while an item is loaded.
#[must_use]
pub fn is_active() -> bool {
    ACTIVE.with(|slot| slot.borrow().is_some())
}

/// Run `f` against the playing item.
pub fn with<R>(f: impl FnOnce(&mut Player) -> R) -> Option<R> {
    ACTIVE.with(|slot| slot.borrow_mut().as_mut().map(f))
}

/// Where the playing file is, and whether it is paused — the two things a
/// server needs to hear about a session. `None` with nothing playing, or with a
/// file whose clock has not started yet: a position nobody knows is not a
/// position of zero.
#[must_use]
pub fn position() -> Option<(f64, bool)> {
    with(|player| {
        let snapshot = player.snapshot();
        snapshot.position.map(|at| (at, snapshot.paused))
    })
    .flatten()
}

/// Window host hook: draw the current video frame into the default framebuffer.
///
/// Called with the window's GL context current, after the clear and before egui
/// paints. `size` is the framebuffer size in pixels; `display` is the glutin
/// display that context belongs to, which is where mpv's GL entry points come
/// from. `native_display` is the window's raw display handle (its X11/Wayland
/// display is what EGL-based hwdec interop needs; see
/// [`RenderContext::create`]), `None` where the host passes nothing.
pub fn render_behind(
    size: [u32; 2],
    display: &glutin::display::Display,
    native_display: Option<RawDisplayHandle>,
) {
    with(|player| player.render_frame(size, display, native_display));
}

impl Player {
    /// Release this item: the render context dies here, the mpv core on the
    /// returned background teardown.
    ///
    /// Taking the fields out is what fixes the order: the render context keeps the
    /// core alive, so `FfiPlayer::drop` defers `mpv_destroy` until that context is
    /// released - which, done the other way round, would run the destroy inline.
    fn teardown(self) -> teardown::Teardown {
        let Player { mpv, render, .. } = self;
        // `mpv_render_context_free` needs the window's GL context current, which
        // it always is on this thread, and it must happen before the core goes
        // (`render.h:122-123`).
        drop(render);
        // `mpv_destroy` waits for the core to shut down and can block for seconds
        // on a stalled stream (`client.h:505-514`), so it must not run on the
        // thread that paints the window.
        teardown::Teardown::spawn(move || drop(mpv))
    }

    fn open(
        request: PlayRequest,
        video: options::Video,
        output: Output,
        repaint: &egui::Context,
    ) -> Result<Self, String> {
        let mut mpv = FfiPlayer::new(None).map_err(|e| format!("could not start mpv: {e}"))?;
        let start = request.start.map(|secs| format!("{secs:.3}"));
        let options = options::list(
            video,
            output,
            prefs::get(),
            &request.title,
            start.as_deref(),
        );
        for (name, value) in options {
            mpv.set_option(name, value)
                .map_err(|e| format!("mpv rejected option {name}: {e}"))?;
        }
        // Embedded, no `loadfile` here: the render context is created on the first
        // window frame, and a file that opens before it fails under vo=libmpv.
        mpv.initialize_link()
            .map_err(|e| format!("could not start mpv: {e}"))?;
        let watched = state::OBSERVED
            .iter()
            .chain(output.is_hdr_window().then_some(&hdr::NEXT_ASKED));
        for name in watched {
            if let Err(e) = mpv.observe_node(name, 0) {
                log::debug!("mpv would not report {name}: {e}");
            }
        }
        // The core is idle until `loadfile`, so these synchronous calls answer
        // at once; they stay synchronous because the item must not open
        // without its header.
        // String lists split a plain value on commas, and a `MediaBrowser` header
        // has four. `change-list … append` adds one whole item; the `-append`
        // option suffix is CLI-only and libmpv answers it "option not found".
        // Both lists are set before `loadfile`, so the first read carries them.
        let header = request.header.expose();
        let lists = std::iter::once(("http-header-fields", header)).chain(
            request
                .sidecars
                .iter()
                .map(|sub| ("sub-files", sub.url.as_str())),
        );
        for (list, value) in lists {
            mpv.command_sync(&["change-list", list, "append", value])
                .map_err(|e| format!("mpv rejected {list}: {e}"))?;
        }
        // The HDR window draws for itself, so its file goes over at once.
        let (load, loading_since) = if output.is_hdr_window() {
            mpv.command_sync(&["loadfile", &request.source])
                .map_err(|_| format!("“{}” could not be opened", request.title))?;
            if request.next.is_some() {
                let ask = format!("set {} yes", hdr::NEXT_ASKED);
                for key in hdr::NEXT_KEYS {
                    if let Err(e) = mpv.command_sync(&["keybind", key, &ask]) {
                        log::debug!("mpv would not bind {key}: {e}");
                    }
                }
            }
            (LoadState::Loading, Some(Instant::now()))
        } else {
            (LoadState::Pending, None)
        };
        Ok(Self {
            mpv,
            props: Props::default(),
            render: None,
            load,
            output,
            repaint: repaint.clone(),
            snapshot: Snapshot {
                sidecars: request.sidecars.clone(),
                ..Snapshot::default()
            },
            slow_poll: None,
            restart: None,
            tracks_applied: false,
            hwdec_logged: false,
            undecoded_polls: 0,
            loading_since,
            ended: None,
            group: None,
            next_asked: false,
            request,
        })
    }

    fn render_frame(
        &mut self,
        size: [u32; 2],
        display: &glutin::display::Display,
        native_display: Option<RawDisplayHandle>,
    ) {
        if self.output.is_hdr_window() {
            return;
        }
        if self.render.is_none() {
            let repaint = self.repaint.clone();
            let wake: Box<dyn Fn() + Send + Sync> = Box::new(move || repaint.request_repaint());
            match RenderContext::create(
                &self.mpv,
                RenderApi::OpenGL,
                Box::new(GlutinResolver::new(display)),
                Some(wake),
                false,
                native_display,
            ) {
                Ok(ctx) => self.render = Some(ctx),
                Err(e) => {
                    self.ended = Some(Ended::Failed(format!("video output failed: {e}")));
                    return;
                }
            }
        }
        // mpv idles until here; the source goes over only once the render
        // context exists, so vo=libmpv never opens a file with nowhere to draw.
        if self.load.load_if_rendered(self.render.is_some()) {
            self.loading_since = Some(Instant::now());
            // Its outcome comes back as a reply with `TOKEN_LOADFILE` (`tick`).
            if self
                .mpv
                .command_async(TOKEN_LOADFILE, &["loadfile", &self.request.source])
                .is_err()
            {
                self.ended = Some(Ended::Unplayable(self.not_opened()));
                return;
            }
        }
        let Some(ctx) = self.render.as_mut() else {
            return;
        };
        let _ = ctx.take_update();
        let Some(options) = frame_options(size) else {
            // A minimised window has no pixels: mpv is told the frame was
            // shown so its timing carries on, and nothing is drawn.
            let skip = RenderOptions {
                fbo: Some(GlFbo {
                    fbo: 0,
                    width: 1,
                    height: 1,
                    internal_format: 0,
                }),
                flip_y: true,
                block_for_target_time: false,
                skip_rendering: true,
            };
            if let Err(e) = ctx.render(&skip) {
                log::debug!("mpv skipped frame failed: {e}");
            }
            return;
        };
        if let Err(e) = ctx.render(&options) {
            self.ended = Some(Ended::Failed(format!("video output failed: {e}")));
        }
    }

    fn not_opened(&self) -> String {
        format!("“{}” could not be opened", self.request.title)
    }

    /// Drain mpv's events and refresh the [`Snapshot`]; call once per UI frame.
    ///
    /// Never waits on mpv: every value comes from events already queued.
    pub fn tick(&mut self) {
        while let Some(event) = self.mpv.next_client_event() {
            match event {
                // The HDR window's own close button and `q` shut the core
                // down; that is the user leaving the item, as Back would be.
                ClientEvent::Shutdown => {
                    self.ended.get_or_insert(Ended::Stopped);
                    return;
                }
                ClientEvent::EndFile {
                    reason: EndReason::Error,
                    error,
                } => {
                    self.ended = Some(Ended::Unplayable(format!(
                        "“{}” could not be played (mpv error {error})",
                        self.request.title
                    )));
                }
                ClientEvent::Property { name, value } => {
                    self.props.apply(&name, value.as_ref());
                    // Each key press is one change to "yes"; setting it back
                    // to "no" readies it for the next.
                    if name == hdr::NEXT_ASKED && hdr::asked(self.props.get(&name).as_deref()) {
                        self.set(hdr::NEXT_ASKED, "no");
                        self.next_asked = true;
                    }
                }
                ClientEvent::Reply { token, error } if error < 0 => {
                    if token == TOKEN_LOADFILE {
                        self.ended = Some(Ended::Unplayable(self.not_opened()));
                    } else {
                        log::debug!("mpv refused a control: error {error}");
                    }
                }
                ClientEvent::EndFile { .. } | ClientEvent::Reply { .. } | ClientEvent::Other => {}
            }
        }
        let now = Instant::now();
        let slow = self
            .slow_poll
            .is_none_or(|last| now.duration_since(last) >= SLOW_POLL);
        if slow {
            self.slow_poll = Some(now);
        }
        self.snapshot.refresh(&self.props, slow);
        if self.request.session.is_some() {
            self.snapshot.duration = self.request.duration.or(self.snapshot.duration);
            let origin = self.request.origin;
            self.snapshot.position = self.snapshot.position.map(|p| p + origin);
        }
        if !self.tracks_applied && !self.snapshot.tracks.is_empty() {
            self.tracks_applied = true;
            self.apply_remembered_tracks();
        }
        if self.snapshot.eof && self.ended.is_none() {
            self.ended = Some(Ended::Finished);
        }
        if slow {
            self.watch_for_undecoded();
            self.watch_for_a_start();
        }
        // One line of proof of what the real render path picked (vaapi,
        // vulkan-copy, "no", …); the value carries no token or path.
        if !self.hwdec_logged && self.snapshot.position.is_some() {
            if let Some(hwdec) = self.snapshot.video.hwdec.as_deref() {
                self.hwdec_logged = true;
                log::info!("mpv hwdec-current: {hwdec}");
            }
        }
    }

    /// A source that has not reached a first position in [`START_TIMEOUT`] is
    /// given up on, so another delivery can be tried while someone is waiting.
    fn watch_for_a_start(&mut self) {
        let Some(since) = self.loading_since else {
            return;
        };
        if self.snapshot.position.is_some() {
            self.loading_since = None;
        } else if self.ended.is_none() && since.elapsed() >= START_TIMEOUT {
            self.ended = Some(Ended::Unplayable(format!(
                "“{}” did not start playing within {} seconds",
                self.request.title,
                START_TIMEOUT.as_secs()
            )));
        }
    }

    /// A stream mpv dropped stays dropped, so a short run of polls that agree
    /// ends the item as unplayable instead of leaving it half-playing.
    fn watch_for_undecoded(&mut self) {
        // The HDR window can also lose its picture to its own output failing,
        // which no other delivery of the item fixes.
        let stream = self
            .snapshot
            .undecoded
            .filter(|kind| *kind != "video" || !self.output.is_hdr_window())
            .filter(|_| self.snapshot.position.is_some() && self.ended.is_none());
        let Some(stream) = stream else {
            self.undecoded_polls = 0;
            return;
        };
        self.undecoded_polls += 1;
        if self.undecoded_polls >= UNDECODED_POLLS {
            self.ended = Some(Ended::Unplayable(format!(
                "the {stream} of “{}” could not be decoded",
                self.request.title
            )));
        }
    }

    /// Where a replacement for this item should open: the last position played,
    /// else the one it was opened at.
    #[must_use]
    pub fn resume_point(&self) -> Option<f64> {
        let asked = Some(self.request.origin).filter(|at| *at > 0.0);
        self.snapshot.position.or(self.request.start).or(asked)
    }

    /// The latest polled state.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Where the picture is presented.
    #[must_use]
    pub fn output(&self) -> Output {
        self.output
    }

    /// What the item was opened with.
    #[must_use]
    pub fn request(&self) -> &PlayRequest {
        &self.request
    }

    /// Set once the item has ended or failed.
    #[must_use]
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }

    /// Whether a key in the HDR window asked for the next episode since the
    /// last call.
    pub fn take_next_asked(&mut self) -> bool {
        std::mem::take(&mut self.next_asked)
    }

    /// Show `text` over the picture for `time`. Only the HDR window has no
    /// other place for a message: this window draws its own.
    pub fn show_text(&self, text: &str, time: Duration) {
        self.cmd(&["show-text", text, &time.as_millis().to_string()]);
    }

    /// Clear a `Finished` state after the user seeks back into the item.
    pub fn resume_after_end(&mut self) {
        if self.ended == Some(Ended::Finished) {
            self.ended = None;
        }
    }

    /// Send a control without waiting for mpv to carry it out.
    fn cmd(&self, args: &[&str]) {
        if let Err(e) = self.mpv.command_async(TOKEN_ANY, args) {
            log::debug!("mpv command {:?} failed: {e}", args.first());
        }
    }

    /// Set a property without waiting for mpv to apply it.
    fn set(&self, name: &str, value: &str) {
        if let Err(e) = self.mpv.set_str_async(TOKEN_ANY, name, value) {
            log::debug!("mpv set {name} failed: {e}");
        }
    }

    /// Flip pause, or ask the group to.
    pub fn toggle_pause(&mut self) {
        let paused = self.snapshot.paused;
        if let Some(asks) = &mut self.group {
            asks.push(if paused {
                Request::Unpause
            } else {
                Request::Pause
            });
            return;
        }
        self.cmd(&["cycle", "pause"]);
    }

    /// Pause or play, whatever the player was doing.
    pub fn set_paused(&self, paused: bool) {
        self.set("pause", if paused { "yes" } else { "no" });
    }

    /// Seek by `secs` (negative goes back), to the nearest keyframe.
    pub fn seek_by(&mut self, secs: f64) {
        // Before the first position report there is nothing to step from.
        let Some(position) = self.snapshot.position else {
            return;
        };
        let target = position + secs;
        if let Some(asks) = &mut self.group {
            asks.push(Request::Seek {
                position: target.max(0.0),
            });
            return;
        }
        if target < self.request.origin {
            return self.seek_to(target, false);
        }
        self.resume_after_end();
        self.cmd(&["seek", &format!("{secs:.3}"), "relative"]);
    }

    /// Seek to `secs` into the item; `exact` decodes to the precise frame.
    ///
    /// A stream cannot go back before where the server started it, so such a
    /// seek is left in [`Player::take_restart`] for the screen to reopen at.
    pub fn seek_to(&mut self, secs: f64, exact: bool) {
        let secs = secs.max(0.0);
        if let Some(asks) = &mut self.group {
            asks.push(Request::Seek { position: secs });
            return;
        }
        self.place(secs, exact);
    }

    /// Seek exactly where the group is: the group's own moves never go back
    /// to it as requests.
    pub fn align(&mut self, secs: f64) {
        self.place(secs.max(0.0), true);
    }

    fn place(&mut self, secs: f64, exact: bool) {
        if self.request.session.is_some() && secs < self.request.origin {
            self.restart = Some(secs);
            return;
        }
        self.resume_after_end();
        let flags = if exact {
            "absolute+exact"
        } else {
            "absolute+keyframes"
        };
        let local = secs - self.request.origin;
        self.cmd(&["seek", &format!("{local:.3}"), flags]);
    }

    /// A seek the stream could not make, to reopen the item at.
    pub fn take_restart(&mut self) -> Option<f64> {
        self.restart.take()
    }

    /// Volume in percent (0-150).
    pub fn set_volume(&self, percent: f64) {
        self.set("volume", &format!("{:.0}", percent.clamp(0.0, 150.0)));
    }

    /// Mute on/off.
    pub fn set_mute(&self, mute: bool) {
        self.set("mute", if mute { "yes" } else { "no" });
    }

    /// Playback speed (0.25-8).
    pub fn set_speed(&self, speed: f64) {
        self.set("speed", &format!("{:.2}", speed.clamp(0.25, 8.0)));
    }

    /// Select an audio track by mpv id, and remember its language for the title.
    pub fn set_audio(&self, id: i64) {
        self.set("aid", &id.to_string());
        let lang = self.track_lang(TrackKind::Audio, id);
        memory::remember(&self.request.title_key, |c| c.audio = lang);
    }

    /// Select a subtitle track by mpv id, or `None` for off, and remember it.
    pub fn set_subtitle(&self, id: Option<i64>) {
        self.set(
            "sid",
            &id.map_or_else(|| "no".to_owned(), |i| i.to_string()),
        );
        let choice = match id {
            None => Some(memory::OFF.to_owned()),
            Some(id) => self.track_lang(TrackKind::Subtitle, id),
        };
        memory::remember(&self.request.title_key, |c| c.subtitle = choice);
    }

    /// mpv numbers each track type separately, so the kind is part of the key.
    fn track_lang(&self, kind: TrackKind, id: i64) -> Option<String> {
        self.snapshot
            .tracks
            .iter()
            .find(|t| t.kind == kind && t.id == id)
            .and_then(|t| t.lang.clone())
    }

    /// Select the languages remembered for this title, where the file has them.
    fn apply_remembered_tracks(&self) {
        let Some(choice) = memory::recall(&self.request.title_key) else {
            return;
        };
        let tracks = &self.snapshot.tracks;
        if let Some(t) = choice
            .audio
            .as_deref()
            .and_then(|lang| memory::pick(tracks, TrackKind::Audio, lang))
        {
            self.set("aid", &t.id.to_string());
        }
        match choice.subtitle.as_deref() {
            Some(memory::OFF) => self.set("sid", "no"),
            Some(lang) => {
                if let Some(t) = memory::pick(tracks, TrackKind::Subtitle, lang) {
                    self.set("sid", &t.id.to_string());
                }
            }
            None => {}
        }
    }

    /// Subtitle delay in seconds.
    pub fn set_sub_delay(&self, secs: f64) {
        self.set("sub-delay", &format!("{secs:.2}"));
    }

    /// Audio delay in seconds.
    pub fn set_audio_delay(&self, secs: f64) {
        self.set("audio-delay", &format!("{secs:.2}"));
    }

    /// Subtitle scale factor (1.0 = default size).
    pub fn set_sub_scale(&self, scale: f64) {
        self.set("sub-scale", &format!("{:.2}", scale.clamp(0.3, 3.0)));
    }

    /// Subtitle vertical position in percent of the screen (100 = bottom).
    pub fn set_sub_pos(&self, pos: i64) {
        self.set("sub-pos", &pos.clamp(0, 150).to_string());
    }

    /// Video zoom as a log2 factor (0 = fit).
    pub fn set_zoom(&self, zoom: f64) {
        self.set("video-zoom", &format!("{zoom:.3}"));
    }

    /// Aspect override ("no" restores the file's own).
    pub fn set_aspect(&self, aspect: &str) {
        self.set("video-aspect-override", aspect);
    }

    /// Apply the carried-over choices ([`prefs::Sticky`]) to this item.
    pub fn apply_sticky(&self, sticky: prefs::Sticky) {
        for (name, value) in sticky.properties() {
            self.set(name, value);
        }
    }

    /// Follow a group: the person's play, pause and seek become requests
    /// ([`Player::take_requests`]) until `false` gives the controls back.
    pub fn follow_group(&mut self, on: bool) {
        self.group = on.then(Vec::new);
        // A group needs every seek on the spot. In a file with no index an
        // exact seek past the cache can land on the next keyframe instead
        // (half a second late in an MPEG stream); starting the demuxer a
        // second early leaves the decoder room to reach the frame asked for.
        self.set("hr-seek-demuxer-offset", if on { "1" } else { "0" });
    }

    /// Whether the controls belong to a group.
    #[must_use]
    pub fn in_group(&self) -> bool {
        self.group.is_some()
    }

    /// The requests the person made since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        self.group.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Jump to a chapter by index.
    pub fn set_chapter(&mut self, index: usize) {
        if let Some(asks) = &mut self.group {
            if let Some((start, _)) = self.snapshot.chapters.get(index) {
                asks.push(Request::Seek { position: *start });
            }
            return;
        }
        self.resume_after_end();
        self.set("chapter", &index.to_string());
    }
}

/// The render target for a window frame of `size` pixels, or `None` when the
/// window has no area (minimised): libmpv rejects a 0x0 target, and that must
/// not end playback.
fn frame_options(size: [u32; 2]) -> Option<RenderOptions> {
    let width = i32::try_from(size[0]).ok().filter(|w| *w > 0)?;
    let height = i32::try_from(size[1]).ok().filter(|h| *h > 0)?;
    Some(RenderOptions {
        fbo: Some(GlFbo {
            fbo: 0,
            width,
            height,
            internal_format: 0,
        }),
        // The default framebuffer is bottom-up; never block the UI thread.
        flip_y: true,
        block_for_target_time: false,
        skip_rendering: false,
    })
}

#[cfg(test)]
mod tests {
    use super::{frame_options, LoadState};

    /// A minimised window reports 0x0; that frame is skipped, never rendered.
    #[test]
    fn a_window_with_no_area_gets_no_render_target() {
        assert!(frame_options([0, 0]).is_none());
        assert!(frame_options([1920, 0]).is_none());
        assert!(frame_options([0, 1080]).is_none());
        assert!(frame_options([u32::MAX, 1080]).is_none());
        let fbo = frame_options([1920, 1080]).and_then(|o| o.fbo);
        assert_eq!(fbo.map(|f| (f.width, f.height)), Some((1920, 1080)));
    }

    /// The ordering that needs no display to prove: the source must not reach
    /// mpv before the render context does, and `loadfile` must fire once.
    #[test]
    fn loadfile_waits_for_the_render_context_and_fires_once() {
        let mut load = LoadState::Pending;
        assert!(!load.load_if_rendered(false), "no render context yet");
        assert_eq!(load, LoadState::Pending);
        assert!(load.load_if_rendered(true), "the render context now exists");
        assert_eq!(load, LoadState::Loading);
        assert!(!load.load_if_rendered(true), "never a second loadfile");
        assert!(!load.load_if_rendered(false), "never a second loadfile");
    }
}
