//! The RetroAchievements screen: signing in with a RetroAchievements account, as emulators do,
//! so the game earns its achievements in Casual mode (see `sb4_cheevos`). The menu at the left
//! moves between the two boxes, Sign In and Back; the window at the right has the boxes and
//! what happened.
//!
//! The password goes to RetroAchievements once, from a thread of its own (the answer can take up
//! to a minute), and is not kept, not even in the box once it is sent. What RetroAchievements
//! answers with is a token, which is kept beside the settings, where the game reads it at start
//! and signs in by itself.

use crate::pages::Layout;
use crate::state::{Focus, Screen, State};
use crate::ui::theme::Ink;
use crate::ui::widgets::{self, MenuItem, ROW, Rows, TEXT, TextField};
use crate::ui::{Cx, NavInput, Sfx, color};
use eframe::egui::{Id, Key, Rect, Ui, vec2};
use sb4_cheevos::Credentials;
use sb4_look::page;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The boxes, by the egui ids their typing is kept under.
fn user_id() -> Id {
    Id::new("cheevos_user")
}

fn password_id() -> Id {
    Id::new("cheevos_password")
}

/// What each line of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    User,
    Password,
    SignIn,
    SignOut,
    Back,
}

/// The RetroAchievements part of the launcher's state.
pub struct Cheevos {
    /// Where the sign-in is kept: the settings folder, where the game looks for it.
    pub dir: PathBuf,
    /// The account signed in, as it was kept.
    pub signed_in: Option<String>,
    /// What is typed in the boxes.
    pub user: String,
    password: String,
    /// The sign-in on its thread, and where its answer arrives.
    job: Option<Receiver<Result<Credentials, String>>>,
    /// Why the last sign-in, or sign-out, did not work.
    pub error: Option<String>,
    /// The box the keys go into next. Given after both boxes are drawn: given at once, the box
    /// below the one Enter was pressed in would take that same Enter as its own.
    want_focus: Option<Id>,
}

impl Cheevos {
    /// With the sign-in kept in `dir`, if there is one.
    pub fn new(dir: PathBuf) -> Cheevos {
        let signed_in = Credentials::load(&dir).map(|c| c.username);
        Cheevos {
            dir,
            signed_in,
            user: String::new(),
            password: String::new(),
            job: None,
            error: None,
            want_focus: None,
        }
    }

    /// A sign-in is waiting for RetroAchievements.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// A user name and password are typed, and no sign-in is waiting.
    pub fn can_sign_in(&self) -> bool {
        !self.busy() && !self.user.trim().is_empty() && !self.password.is_empty()
    }

    /// Sends the user name and password to RetroAchievements from a thread of its own. The
    /// password leaves the box as it goes.
    fn sign_in(&mut self) {
        if !self.can_sign_in() {
            return;
        }
        let user = self.user.trim().to_string();
        let password = std::mem::take(&mut self.password);
        let (sender, answer) = channel();
        let spawned = std::thread::Builder::new().name("cheevos-sign-in".into()).spawn(move || {
            let product = format!("FaceShip/{}", env!("CARGO_PKG_VERSION"));
            let _ = sender.send(sb4_cheevos::sign_in_with_password(&product, &user, &password));
        });
        match spawned {
            Ok(_) => {
                self.error = None;
                self.job = Some(answer);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Takes in the answer to a sign-in once it has come: the token is kept, or why it did not
    /// work is shown. Returns what to say of it in passing.
    fn poll(&mut self) -> Option<String> {
        let answer = match self.job.as_ref()?.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("The sign-in stopped before RetroAchievements answered.".to_string()),
        };
        self.job = None;
        match answer.and_then(|credentials| match credentials.save(&self.dir) {
            Ok(()) => Ok(credentials.username),
            Err(e) => Err(format!("The sign-in could not be kept: {e}")),
        }) {
            Ok(name) => {
                self.signed_in = Some(name.clone());
                self.user.clear();
                Some(format!("Signed in to RetroAchievements as {name}"))
            }
            Err(why) => {
                self.error = Some(why);
                None
            }
        }
    }

    /// Forgets the kept sign-in: the game no longer signs in.
    fn sign_out(&mut self) -> Option<String> {
        match Credentials::forget(&self.dir) {
            Ok(()) => {
                self.signed_in = None;
                self.error = None;
                Some("Signed out of RetroAchievements".to_string())
            }
            Err(e) => {
                self.error = Some(format!("Could not sign out: {e}"));
                None
            }
        }
    }
}

impl State {
    /// Takes in a sign-in that has been answered, on whichever screen is up.
    pub fn poll_cheevos(&mut self, now: f64) {
        if let Some(said) = self.cheevos.poll() {
            self.show_toast(said, now);
        }
    }

    /// The lines of the menu, with what each does.
    fn achievements_menu(&self) -> (Vec<Act>, Vec<MenuItem<'static>>) {
        let c = &self.cheevos;
        let entries = if c.signed_in.is_some() {
            vec![(Act::SignOut, MenuItem::new("Sign Out")), (Act::Back, MenuItem::new("Back").back())]
        } else {
            vec![
                (Act::User, MenuItem::new("User Name").enabled(!c.busy())),
                (Act::Password, MenuItem::new("Password").enabled(!c.busy())),
                (Act::SignIn, MenuItem::new("Sign In").enabled(c.can_sign_in())),
                (Act::Back, MenuItem::new("Back").back()),
            ]
        };
        entries.into_iter().unzip()
    }

    pub(crate) fn draw_achievements(&mut self, ui: &mut Ui, cx: &Cx, l: &Layout, nav: NavInput) {
        let (acts, items) = self.achievements_menu();
        if nav.back {
            cx.sfx(Sfx::Back);
            self.leave_achievements(cx.time);
            return;
        }
        // The cursor stays on the menu when it loses lines (signing in or out).
        *self.cursor() = (*self.cursor()).min(acts.len() - 1);
        if let Some(picked) = self.screen_menu(ui, cx, l, "achievements_menu", &items, nav) {
            match acts[picked] {
                Act::User => self.cheevos.want_focus = Some(user_id()),
                Act::Password => self.cheevos.want_focus = Some(password_id()),
                Act::SignIn => self.cheevos.sign_in(),
                Act::SignOut => {
                    if let Some(said) = self.cheevos.sign_out() {
                        self.show_toast(said, cx.time);
                    }
                }
                Act::Back => {
                    self.leave_achievements(cx.time);
                    return;
                }
            }
        }
        // Keys never go into the window: the boxes take typing, and the menu moves between them.
        self.focus = Focus::Menu;
        // The box the menu's bar is on is marked, as the Game Files screen marks its paths.
        let on = widgets::menu_bar(ui.ctx(), Id::new("achievements_menu")).unwrap_or(*self.cursor());
        let lit = acts.get(on).copied();

        let s = cx.s;
        let panel = l.panel;
        widgets::panel(ui, cx, panel);
        widgets::panel_title(ui, cx, panel, "RetroAchievements");
        let c = &self.cheevos;
        let foot = match &c.signed_in {
            Some(name) => format!("Signed in as {name}"),
            None if c.busy() => "Signing in...".to_string(),
            None => "Not signed in".to_string(),
        };
        widgets::panel_foot(ui, cx, panel, &foot);
        let mut rows = Rows::new(page::panel_content(panel, s), s);

        rows.heading(ui, cx, "Account");
        if let Some(name) = &self.cheevos.signed_in {
            let strip = rows.strip(30.0);
            widgets::left_ink(ui, cx, strip, &format!("Signed in as {name}"), TEXT * s, Ink::plain(color::GOOD));
            rows.note(ui, cx, "The game signs in by itself when it starts, and shows each achievement as you earn it.", color::DIM);
            rows.note(ui, cx, "Sign out to use another account. The game earns no achievements until you sign in again.", color::DIM);
        } else {
            let busy = self.cheevos.busy();
            let mut submit = false;
            for (act, label, hint, id) in [
                (Act::User, "User Name", "Your RetroAchievements user name", user_id()),
                (Act::Password, "Password", "Your RetroAchievements password", password_id()),
            ] {
                let title = rows.strip(28.0);
                let field = rows.strip(ROW);
                rows.space(4.0);
                if lit == Some(act) && !ui.memory(|m| m.has_focus(id)) {
                    let block = Rect::from_min_max(title.min - vec2(12.0 * s, 4.0 * s), field.max + vec2(8.0 * s, 6.0 * s));
                    widgets::focus_band(ui, cx, block);
                }
                widgets::left_ink(ui, cx, title, label, TEXT * s, Ink::plain(color::CHOSEN));
                let password = act == Act::Password;
                let text = if password { &mut self.cheevos.password } else { &mut self.cheevos.user };
                let response = TextField::new(id, hint).password(password).enabled(!busy).show(ui, cx, field, text);
                // Enter in the user name goes on to the password; Enter in the password signs in.
                if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if password {
                        submit = true;
                    } else {
                        self.cheevos.want_focus = Some(password_id());
                    }
                }
            }
            if let Some(id) = self.cheevos.want_focus.take() {
                ui.memory_mut(|m| m.request_focus(id));
            }
            if submit {
                self.cheevos.sign_in();
            }
            if self.cheevos.busy() {
                rows.note(ui, cx, "Signing in...", color::ACCENT);
            }
            rows.space(4.0);
            rows.note(
                ui,
                cx,
                "Achievements are earned in Casual mode. Your password is sent to RetroAchievements once and is not kept; a sign-in token is kept on this PC.",
                color::DIM,
            );
            rows.note(ui, cx, "No account yet? Make one for free at retroachievements.org.", color::FAINT);
        }
        if let Some(error) = &self.cheevos.error {
            rows.space(4.0);
            rows.note(ui, cx, error, color::BAD);
        }
    }

    /// Back to Home. A password typed and not sent does not stay behind in the box.
    fn leave_achievements(&mut self, now: f64) {
        self.cheevos.password.clear();
        self.cheevos.want_focus = None;
        self.go(Screen::Home, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sb4-cheevos-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A sign-in whose answer is `answer`, as if RetroAchievements had given it.
    fn answered(c: &mut Cheevos, answer: Result<Credentials, String>) {
        let (sender, receiver) = channel();
        sender.send(answer).unwrap();
        c.job = Some(receiver);
    }

    #[test]
    fn a_sign_in_keeps_the_token_for_the_game_and_signing_out_forgets_it() {
        let dir = dir("in-out");
        let mut c = Cheevos::new(dir.clone());
        assert_eq!(c.signed_in, None);
        c.user = "Mario".into();
        answered(&mut c, Ok(Credentials { username: "Mario".into(), token: "t0k3n".into() }));
        assert!(c.busy());
        assert_eq!(c.poll().as_deref(), Some("Signed in to RetroAchievements as Mario"));
        assert!(!c.busy());
        assert_eq!(c.signed_in.as_deref(), Some("Mario"));
        // What the game reads at start, and what the launcher reads when it opens again.
        assert_eq!(Credentials::load(&dir).map(|k| k.token).as_deref(), Some("t0k3n"));
        assert_eq!(Cheevos::new(dir.clone()).signed_in.as_deref(), Some("Mario"));

        assert!(c.sign_out().is_some());
        assert_eq!(c.signed_in, None);
        assert_eq!(Credentials::load(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_sign_in_says_why_and_keeps_nothing() {
        let dir = dir("refused");
        let mut c = Cheevos::new(dir.clone());
        answered(&mut c, Err("Invalid User/Password combination. Please try again".into()));
        assert_eq!(c.poll(), None);
        assert_eq!(c.signed_in, None);
        assert_eq!(c.error.as_deref(), Some("Invalid User/Password combination. Please try again"));
        assert_eq!(Credentials::load(&dir), None);
        // Nothing waiting: nothing to take in.
        assert_eq!(c.poll(), None);
    }

    #[test]
    fn signing_in_needs_a_name_and_a_password_and_sends_the_password_once() {
        let mut c = Cheevos::new(dir("needs"));
        assert!(!c.can_sign_in());
        c.user = "  ".into();
        c.password = "secret".into();
        assert!(!c.can_sign_in(), "a name of spaces only");
        c.user = "Mario".into();
        assert!(c.can_sign_in());
        // While one is waiting, no other can start; the answer here is made up, not asked for.
        answered(&mut c, Err("not asked".into()));
        assert!(!c.can_sign_in());
    }
}
