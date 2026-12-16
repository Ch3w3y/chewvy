//! Taking in a restarted worker's start-up without moving the user.
//!
//! When the worker panics it is started again ([`crate::diag::supervise`]),
//! and a fresh start says everything a first start says: "Signed in. Finding
//! your servers…", the connected server's libraries (which open Home), or "no
//! Plex account" (which opens the first-run choice). Applied as they are, they
//! would yank someone browsing a library or a detail page back to Home.
//!
//! The worker brackets that start-up: [`Ev::WorkerRestarted`] goes out before
//! the restarted body's first answer and [`Ev::WorkerReady`] after its last,
//! all on the one channel, so everything between the two is start-up. While
//! [`Ui::resuming`](super::Ui) is set, [`admit`] decides what each of those
//! answers may still do. Commands the window sent meanwhile are answered after
//! `WorkerReady`, so their answers are never filtered.

use crate::watch::Ev;

use super::Screen;

/// What a start-up answer may do while the worker resumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Admit {
    /// Apply it as on a first start.
    Apply,
    /// Take in its data and leave the screen where it is.
    Quiet,
    /// Drop it: it would only move the user, or repeat a line already shown.
    Drop,
}

/// What `ev`, sent by a restarted worker's start-up, may do while `screen`
/// is shown.
///
/// The screens before a connected shell (starting, the pairing code, the
/// server picker) wait on worker state that did not survive the restart, so
/// they take the new start-up whole. On the first-run choice and in the
/// connected shell the user has moved on: data is refreshed, navigation is not.
pub(super) fn admit(ev: &Ev, screen: &Screen) -> Admit {
    let waiting = matches!(
        screen,
        Screen::Starting | Screen::Pairing { .. } | Screen::Servers(_)
    );
    if waiting {
        return Admit::Apply;
    }
    let connected = matches!(screen, Screen::Connected);
    match ev {
        // "Signed in. Finding your servers…" over a screen already showing them.
        Ev::Status(_) => Admit::Drop,
        // The same server's libraries again: refresh the rail, keep the page.
        Ev::Sections { .. } if connected => Admit::Quiet,
        // On the first-run choice a stored sign-in the restart found is news.
        Ev::Sections { .. } => Admit::Apply,
        // Connected, this only fills Settings' switcher (see `Ui::apply`).
        Ev::Servers(_) if connected => Admit::Apply,
        Ev::Servers(_) => Admit::Drop,
        // "No Plex account" is what every start without one says; the user
        // is already past it, on Jellyfin or choosing.
        Ev::NoPlex => Admit::Drop,
        // Fresh handles (artwork, Jellyfin pool), the source registry, errors
        // and anything else carry data and never move the screen by themselves.
        _ => Admit::Apply,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections() -> Ev {
        Ev::Sections {
            server: "Den".into(),
            sections: vec![("1".into(), "Films".into())],
        }
    }

    fn pairing() -> Screen {
        Screen::Pairing {
            code: "ABCD".into(),
            url: "https://plex.tv/link".into(),
        }
    }

    #[test]
    fn a_connected_shell_keeps_its_page_through_a_restart() {
        let screen = Screen::Connected;
        assert_eq!(admit(&sections(), &screen), Admit::Quiet);
        assert_eq!(admit(&Ev::NoPlex, &screen), Admit::Drop);
        assert_eq!(
            admit(&Ev::Status("Signed in…".into()), &screen),
            Admit::Drop
        );
        // Servers only fills the switcher there, so it may land.
        assert_eq!(admit(&Ev::Servers(vec![]), &screen), Admit::Apply);
    }

    #[test]
    fn errors_and_data_always_land() {
        for screen in [Screen::Connected, Screen::Welcome, Screen::Starting] {
            assert_eq!(admit(&Ev::Error("x".into()), &screen), Admit::Apply);
            assert_eq!(admit(&Ev::WorkerReady, &screen), Admit::Apply);
        }
    }

    #[test]
    fn the_first_run_choice_is_not_reset_by_a_restart() {
        let screen = Screen::Welcome;
        assert_eq!(admit(&Ev::NoPlex, &screen), Admit::Drop);
        assert_eq!(
            admit(&Ev::Servers(vec!["Den".into()]), &screen),
            Admit::Drop
        );
        assert_eq!(admit(&Ev::Status("…".into()), &screen), Admit::Drop);
        // A sign-in the restart found on file is real news there.
        assert_eq!(admit(&sections(), &screen), Admit::Apply);
    }

    #[test]
    fn screens_waiting_on_the_worker_take_the_new_start_up_whole() {
        for screen in [Screen::Starting, pairing(), Screen::Servers(vec![])] {
            assert_eq!(admit(&sections(), &screen), Admit::Apply);
            assert_eq!(admit(&Ev::NoPlex, &screen), Admit::Apply);
            assert_eq!(admit(&Ev::Status("…".into()), &screen), Admit::Apply);
        }
    }
}
