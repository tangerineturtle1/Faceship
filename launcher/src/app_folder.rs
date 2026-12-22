//! Android: where the game files are read from. The app's own folder, or a folder of the player's
//! own in shared storage (its `extracted` and `hd/pack`), which more than one copy of the app can
//! read, so that the game is copied to the device once. The app reads it by its path, which takes
//! Android's "All files access": asked for only here, once the player has been told why.

use crate::app_files::Answer;
use crate::host::{FolderPick, Host, shared_folder};
use crate::state::State;
use crate::ui::Cx;
use egui::{Id, Rect, pos2, vec2};
use sb4_look::page::Popup;
use sb4_look::settings::question;
use std::path::PathBuf;

pub(crate) fn folder_list() -> Id {
    Id::new("app_folder_list")
}

/// The lines of the list, in order: the app's folder, the player's own where there is one, and
/// another to choose.
const APP_FOLDER: usize = 0;

impl State {
    pub(crate) fn open_folder_list(&mut self, now: f64) {
        let shared = self.settings.launcher.game_folder.clone();
        let mut items = vec!["The app's own folder".to_string()];
        items.extend(shared.as_ref().map(|folder| folder.display().to_string()));
        items.push("Choose a folder...".into());
        let on = usize::from(shared.is_some());
        let anchor = self.saves.anchor.unwrap_or(Rect::from_min_size(pos2(40.0, 100.0), vec2(400.0, 40.0)));
        self.popup = Some(Popup { id: folder_list(), anchor, items, selected: Some(on), cursor: on, opened_at: now });
    }

    /// The line picked from the list.
    pub(crate) fn folder_list_picked(&mut self, index: usize, now: f64) {
        let shared = self.settings.launcher.game_folder.is_some();
        match index {
            APP_FOLDER => self.use_game_folder(None, now),
            1 if shared => {}
            _ => match self.files_held() {
                Some(why) => self.show_toast(why, now),
                None => self.app.folder_question = Some(0),
            },
        }
    }

    /// Says what a folder of their own means before Android asks for "All files access".
    pub(crate) fn draw_folder_question(&mut self, ctx: &egui::Context, cx: &Cx, below: Rect, host: &Host) {
        let Some(focus) = &mut self.app.folder_question else { return };
        let lines = [
            "The game files can stay in a folder of your own, where every copy of this app on the device reads the same ones. Your saves and settings stay in each app.".to_string(),
            "To read them there, Android asks you to allow this app All files access. It reads only the game files and the HD texture pack from that folder, and Import Game Bundle puts them there.".to_string(),
            "In the folder, the game files are in extracted and the HD texture pack in hd/pack, as a game bundle has them.".to_string(),
        ];
        let answer = question(ctx, cx, below, "app_folder", "Use a folder of your own", &lines, ["Choose Folder", "Cancel"], focus);
        if let Some(yes) = answer {
            self.app.folder_question = None;
            if yes {
                let host = host.clone();
                self.ask_app(move || match host.pick_game_folder() {
                    Ok(pick) => Answer::Folder(pick),
                    Err(why) => Answer::Refused("This folder can't be used", why),
                });
            }
        }
    }

    /// What the player chose in Android's settings and its folder picker.
    pub(crate) fn folder_picked(&mut self, pick: FolderPick, now: f64) {
        match pick {
            FolderPick::Nothing => {}
            FolderPick::NoAccess => self.show_modal(
                "All files access is off",
                vec!["This app reads a folder of your own only with All files access. Allow it for this app in Android's settings, then choose the folder again.".into()],
            ),
            FolderPick::NotLocal => self.show_modal(
                "This folder can't be used",
                vec!["Choose a folder on this device's storage or its SD card: the game reads its files where they are.".into()],
            ),
            FolderPick::Chosen(picked) => match shared_folder(&picked) {
                Ok(folder) => self.use_game_folder(Some(folder), now),
                Err(why) => self.show_modal("This folder can't be used", vec![why.into()]),
            },
        }
    }

    /// Reads the game from `folder` of the player's own from now on, or from the app's own folder
    /// where it is none, and writes so to the settings at once.
    pub(crate) fn use_game_folder(&mut self, folder: Option<PathBuf>, now: f64) {
        if let Some(why) = self.files_held() {
            self.show_toast(why, now);
            return;
        }
        let Some(host) = self.host.clone() else { return };
        if folder == self.settings.launcher.game_folder {
            return;
        }
        self.host = Some(host.with_shared(folder.clone()));
        self.settings.launcher.game_folder = folder.clone();
        self.adopt_checkout_game_folder();
        self.game_files_replaced();
        self.hd_changed();
        match &folder {
            Some(folder) => self.show_toast(format!("The game is read from {}", folder.display()), now),
            None => self.show_toast("The game is read from the app's own folder", now),
        }
    }
}
