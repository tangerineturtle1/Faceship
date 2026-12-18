//! The Mods screen: the mods in the mods folder, each turned on or off for the game's next
//! start (`[game] mods`), and GameBanana's list of the game's mods, any of which is downloaded,
//! checked and installed with a click ([`crate::gamebanana`], [`crate::mod_install`]). The game
//! reads the mods turned on as Riivolution does (`sb4_hw::riivolution`).
//!
//! Everything slow (the list, a download) runs on a thread and talks to the window through a
//! channel, as reading the game's files does.

use crate::gamebanana::{self, Listed};
use crate::mod_install;
use crate::state::{Focus, Screen, State};
use crate::ui::widgets::{self, MenuItem, TEXT};
use crate::ui::{Cx, NavInput, Sfx, color};
use eframe::egui::{Id, Rect, Sense, Ui, pos2, vec2};
use sb4_look::page;
use sb4_look::settings::Layout;
use sb4_settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The mods in the mods folder.
    #[default]
    Installed,
    /// GameBanana's list.
    Browse,
}

/// GameBanana's answer for a page of its list: the mods on it and how many it has in all.
type ListAnswer = Result<(Vec<Listed>, u64), String>;

/// What a download says as it goes.
enum Progress {
    Bytes(u64, u64),
    Done(Result<Vec<String>, String>),
}

/// The Mods screen's own state.
#[derive(Default)]
pub struct ModsPage {
    pub view: View,
    /// The folders in the mods folder, read when the screen opens and after an install.
    installed: Vec<String>,
    listed: Vec<Listed>,
    total: u64,
    page: u32,
    /// The page asked for, and its answer to come.
    list_job: Option<(u32, Receiver<ListAnswer>)>,
    download: Option<Receiver<Progress>>,
    /// What the panel's foot says: the last thing done, or what failed.
    status: String,
    /// When the screen was entered last that the mods folder was read for (`State::screen_changed`).
    read_for: Option<f64>,
}

/// The mod folders in `dir`: every folder not starting with `.`, sorted.
pub fn folders(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Turns the mod `name` on (after the others: the ones on before it win) or off.
pub fn set_on(mods: &mut Vec<String>, name: &str, on: bool) {
    mods.retain(|m| m != name);
    if on {
        mods.push(name.to_string());
    }
}

/// Downloads mod `listed`'s first file GameBanana's scan calls clean and installs it in `dir`.
fn get(listed: &Listed, dir: &Path, progress: impl Fn(u64, u64)) -> Result<Vec<String>, String> {
    let files = gamebanana::files(listed.id)?;
    let file = files
        .iter()
        .find(|f| f.scan == "clean" && f.name.to_lowercase().ends_with(".zip"))
        .ok_or_else(|| format!("{} has no zip file GameBanana's scan calls clean: get it from its page and unpack it into the mods folder", listed.name))?;
    let downloads = dir.join(".downloads");
    let archive = gamebanana::download(file, &downloads, |done| progress(done, file.size))?;
    let installed = mod_install::install(&archive, &listed.name, dir);
    let _ = std::fs::remove_file(&archive);
    installed
}

impl State {
    pub(crate) fn mods_dir(&self) -> PathBuf {
        Settings::mods_dir(&self.settings_path)
    }

    /// Reads the mods folder again.
    pub(crate) fn refresh_mods(&mut self) {
        self.mods.installed = folders(&self.mods_dir());
    }

    /// Takes in what the list and a download have said: every frame, on any screen, so that a
    /// mod downloaded while the player is elsewhere is still turned on (and said).
    pub(crate) fn poll_mods(&mut self) {
        if let Some((page, job)) = &self.mods.list_job {
            let page = *page;
            match job.try_recv() {
                Ok(Ok((listed, total))) => {
                    // A next page adds to the list; the first is the list.
                    if page > 1 {
                        self.mods.listed.extend(listed);
                    } else {
                        self.mods.listed = listed;
                    }
                    self.mods.page = page;
                    self.mods.total = total;
                    self.mods.status.clear();
                    self.mods.list_job = None;
                }
                Ok(Err(e)) => {
                    self.mods.status = e;
                    self.mods.list_job = None;
                }
                Err(TryRecvError::Disconnected) => self.mods.list_job = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        while let Some(job) = &self.mods.download {
            match job.try_recv() {
                Ok(Progress::Bytes(done, size)) => {
                    self.mods.status = if size > 0 { format!("Downloading: {} of {} MB", done >> 20, size.max(1) >> 20) } else { format!("Downloading: {} MB", done >> 20) };
                }
                Ok(Progress::Done(Ok(made))) => {
                    for name in &made {
                        set_on(&mut self.settings.game.mods, name, true);
                    }
                    self.mods.status = format!("Installed and turned on: {}. It plays from the game's next start.", made.join(", "));
                    self.mods.download = None;
                    self.refresh_mods();
                }
                Ok(Progress::Done(Err(e))) => {
                    self.mods.status = e;
                    self.mods.download = None;
                }
                Err(TryRecvError::Disconnected) => self.mods.download = None,
                Err(TryRecvError::Empty) => break,
            }
        }
    }

    /// Asks GameBanana for a page of its list (1: the list anew).
    fn ask_list(&mut self, page: u32) {
        let (tx, rx) = channel();
        self.mods.status = "Asking GameBanana…".into();
        std::thread::spawn(move || {
            let _ = tx.send(gamebanana::list(page));
        });
        self.mods.list_job = Some((page, rx));
    }

    pub(crate) fn draw_mods(&mut self, ui: &mut Ui, cx: &Cx, l: &Layout, nav: NavInput) {
        const BACK: usize = 3;
        if self.mods.read_for != Some(self.screen_changed) {
            self.mods.read_for = Some(self.screen_changed);
            self.refresh_mods();
        }
        let items = [
            MenuItem::new("Installed"),
            MenuItem::new("GameBanana"),
            MenuItem::new("Open Mods Folder"),
            MenuItem::new("Back").back(),
        ];
        let in_panel = self.focus == Focus::Panel;
        let nav_menu = self.panel_keys(nav);
        if !in_panel {
            if nav.back {
                cx.sfx(Sfx::Back);
                self.go(Screen::Home, cx.time);
                return;
            }
            if nav.right {
                cx.sfx(Sfx::Select);
                self.enter_panel();
            }
        }
        match self.screen_menu(ui, cx, l, "mods_menu", &items, nav_menu) {
            Some(0) => {
                self.mods.view = View::Installed;
                self.refresh_mods();
                self.enter_panel();
            }
            Some(1) => {
                self.mods.view = View::Browse;
                if self.mods.listed.is_empty() && self.mods.list_job.is_none() {
                    self.ask_list(1);
                }
                self.enter_panel();
            }
            Some(2) => {
                let dir = self.mods_dir();
                if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| crate::saves::open_folder(&dir)) {
                    self.mods.status = format!("{} could not be opened: {e}", dir.display());
                }
            }
            Some(BACK) => {
                self.go(Screen::Home, cx.time);
                return;
            }
            _ => {}
        }

        let s = cx.s;
        let panel = l.panel;
        widgets::panel(ui, cx, panel);
        widgets::panel_title(ui, cx, panel, if self.mods.view == View::Installed { "Mods" } else { "GameBanana" });
        let foot = if self.mods.status.is_empty() { "Turned on, a mod plays from the game's next start.".to_string() } else { self.mods.status.clone() };
        widgets::panel_foot(ui, cx, panel, &foot);
        let content = Rect::from_min_max(
            pos2(panel.left() + 12.0 * s, panel.top() + (widgets::BAND_TOP + 10.0) * s),
            pos2(panel.right() - 24.0 * s, panel.bottom() - (widgets::BAND_BOTTOM + 8.0) * s),
        );
        let keys = if in_panel && self.focus == Focus::Panel { nav } else { NavInput::default() };
        match self.mods.view {
            View::Installed => self.draw_installed(ui, cx, content, keys),
            View::Browse => self.draw_browse(ui, cx, content, keys),
        }
    }

    fn draw_installed(&mut self, ui: &mut Ui, cx: &Cx, content: Rect, keys: NavInput) {
        let dir = self.mods_dir();
        self.scrolled_rows(ui, cx, content, "mods_installed", keys, |state, ui, rows| {
            if state.mods.installed.is_empty() {
                rows.note(ui, cx, "No mods yet. Get one from GameBanana, or unpack one into the mods folder: a mod is a folder with a riivolution folder in it.", color::FAINT);
                rows.note(ui, cx, &dir.display().to_string(), color::FAINT);
                return;
            }
            for name in state.mods.installed.clone() {
                let mut on = state.settings.game.mods.contains(&name);
                page::switch_row(ui, cx, rows, &name, &format!("mod_{name}"), &mut on);
                if on != state.settings.game.mods.contains(&name) {
                    set_on(&mut state.settings.game.mods, &name, on);
                }
            }
            rows.space(8.0);
            rows.note(ui, cx, "Where two mods replace the same file, the one turned on first wins.", color::FAINT);
        });
    }

    fn draw_browse(&mut self, ui: &mut Ui, cx: &Cx, content: Rect, keys: NavInput) {
        let s = cx.s;
        let busy = self.mods.download.is_some();
        let mut chosen = None;
        let mut next_page = None;
        self.scrolled_rows(ui, cx, content, "mods_browse", keys, |state, ui, rows| {
            if state.mods.list_job.is_some() && state.mods.listed.is_empty() {
                rows.note(ui, cx, "Asking GameBanana…", color::FAINT);
                return;
            }
            for (i, listed) in state.mods.listed.iter().enumerate() {
                let rect = rows.row(ui, cx, 40.0);
                let id = Id::new(("gamebanana_mod", listed.id));
                let response = ui.interact(rect.expand2(vec2(12.0 * s, 3.0 * s)), id, if busy { Sense::hover() } else { Sense::click() });
                if response.hovered() {
                    cx.hover_tick(id);
                }
                let text = format!("{}  ·  {}  ·  {}", listed.name, listed.author, listed.category);
                widgets::left_text(ui, cx, rect, &text, TEXT * s, if busy { color::FAINT } else { color::TEXT });
                let pressed = rows.keys().is_some_and(|k| k.select);
                if !busy && (response.clicked() || pressed) {
                    cx.sfx(Sfx::Select);
                    chosen = Some(i);
                }
            }
            let shown = u64::from(state.mods.page) * u64::from(gamebanana::PER_PAGE);
            if shown < state.mods.total {
                rows.space(6.0);
                let rect = rows.row(ui, cx, 36.0);
                let pressed = rows.keys().is_some_and(|k| k.select);
                if widgets::button(ui, cx, Rect::from_min_size(rect.min, vec2(200.0 * s, rect.height())), Id::new("gamebanana_next"), "More", widgets::Kind::Quiet, true) || pressed {
                    next_page = Some(state.mods.page + 1);
                }
            }
            rows.space(8.0);
            rows.note(ui, cx, "A click downloads the mod's zip from GameBanana, if GameBanana's own scan of it is clean, checks it, and installs and turns it on.", color::FAINT);
        });
        if let Some(page) = next_page
            && self.mods.list_job.is_none()
        {
            self.ask_list(page);
        }
        if let Some(i) = chosen {
            let listed = self.mods.listed[i].clone();
            let dir = self.mods_dir();
            let (tx, rx) = channel();
            self.mods.status = format!("Getting {}…", listed.name);
            std::thread::spawn(move || {
                let progress = tx.clone();
                let result = get(&listed, &dir, move |done, size| {
                    let _ = progress.send(Progress::Bytes(done, size));
                });
                let _ = tx.send(Progress::Done(result));
            });
            self.mods.download = Some(rx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_turned_on_go_after_the_others() {
        let mut mods = vec!["a".to_string(), "b".to_string()];
        set_on(&mut mods, "c", true);
        set_on(&mut mods, "a", false);
        set_on(&mut mods, "b", true);
        assert_eq!(mods, ["c", "b"]);
    }

    /// Talks to GameBanana: `cargo test -p sb4-launcher -- --ignored gamebanana_mod`.
    #[test]
    #[ignore = "downloads a mod from GameBanana"]
    fn a_gamebanana_mod_is_downloaded_and_installed() {
        let dir = std::env::temp_dir().join(format!("sb4-mods-gamebanana-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (listed, total) = gamebanana::list(1).expect("the list");
        assert!(total > 0 && !listed.is_empty());
        let mut tried = Vec::new();
        for one in &listed {
            match get(one, &dir, |_, _| {}) {
                Ok(made) => {
                    eprintln!("installed {} ({}) as {made:?}", one.name, one.id);
                    for name in &made {
                        let riivolution = std::fs::read_dir(dir.join(name)).unwrap().flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("riivolution"));
                        assert!(riivolution, "{name} has no riivolution folder");
                    }
                    assert_eq!(folders(&dir), made);
                    let _ = std::fs::remove_dir_all(&dir);
                    return;
                }
                Err(e) => tried.push(format!("{}: {e}", one.name)),
            }
        }
        panic!("no mod of the first page installed: {tried:#?}");
    }

    #[test]
    fn the_folders_are_the_mods() {
        let dir = std::env::temp_dir().join(format!("sb4-mods-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for name in ["Luigi", ".downloads", "beta"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        std::fs::write(dir.join("readme.txt"), "").unwrap();
        assert_eq!(folders(&dir), ["beta", "Luigi"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
