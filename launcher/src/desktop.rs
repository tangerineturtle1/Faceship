//! The system's own dialogs (file pickers and message boxes), and its way of opening a folder or
//! a link.
//!
//! On Windows and macOS the dialogs are `rfd`'s, as they always were. On Linux `rfd` asks the
//! desktop's portal (xdg-desktop-portal) for a file picker and falls back only to GNOME's
//! `zenity`, and its message boxes are only ever `zenity`'s. Not every desktop has those: KDE
//! often has no `zenity`, and Hyprland's and Sway's portals have no part that picks files. There
//! the pickers would silently do nothing and every question would come back as Cancel, so the
//! first start's question would be taken as "close" with nothing ever shown. On Linux, then, the
//! portal is asked only where it can pick files, then `zenity`, then KDE's `kdialog`; and a
//! message box that no program can show says so to the caller, which decides what keeps the
//! launcher going.

use std::path::PathBuf;

/// What a file picker chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
    /// A new file's place, with the name the picker starts with.
    Save(String),
}

/// A file picker to show: built like `rfd::FileDialog`, shown with [`FileAsk::show`].
#[derive(Clone, Debug)]
pub struct FileAsk {
    kind: Kind,
    title: String,
    directory: Option<PathBuf>,
    /// Each filter's name and its extensions, `"*"` for every file.
    filters: Vec<(String, Vec<String>)>,
}

impl FileAsk {
    fn new(kind: Kind, title: &str) -> FileAsk {
        FileAsk { kind, title: title.to_string(), directory: None, filters: Vec::new() }
    }

    /// Picks a file that is there.
    pub fn file(title: &str) -> FileAsk {
        FileAsk::new(Kind::File, title)
    }

    /// Picks a folder that is there.
    pub fn folder(title: &str) -> FileAsk {
        FileAsk::new(Kind::Folder, title)
    }

    /// Picks where a new file goes, starting with `name`.
    pub fn save(title: &str, name: &str) -> FileAsk {
        FileAsk::new(Kind::Save(name.to_string()), title)
    }

    /// The folder the picker opens in, when there is one.
    pub fn directory(mut self, directory: Option<PathBuf>) -> FileAsk {
        self.directory = directory;
        self
    }

    /// A filter the player can choose: files with one of `extensions`, or every file for `"*"`.
    pub fn filter(mut self, name: &str, extensions: &[&str]) -> FileAsk {
        self.filters.push((name.to_string(), extensions.iter().map(|e| e.to_string()).collect()));
        self
    }

    /// `rfd`'s picker for this, with these filters.
    fn rfd(&self, filters: &[(String, Vec<String>)]) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = &self.directory {
            dialog = dialog.set_directory(dir);
        }
        dialog = dialog.set_title(&self.title);
        for (name, extensions) in filters {
            dialog = dialog.add_filter(name, extensions.as_slice());
        }
        if let Kind::Save(name) = &self.kind {
            dialog = dialog.set_file_name(name);
        }
        dialog
    }

    fn show_rfd(&self, filters: &[(String, Vec<String>)]) -> Option<PathBuf> {
        let dialog = self.rfd(filters);
        match self.kind {
            Kind::File => dialog.pick_file(),
            Kind::Folder => dialog.pick_folder(),
            Kind::Save(_) => dialog.save_file(),
        }
    }

    /// Shows the picker and waits for it: `None` when the player backed out (or, on Linux, when
    /// the desktop has nothing to pick with; see [`can_pick`]).
    #[cfg(any(windows, target_os = "macos"))]
    pub fn show(self) -> Option<PathBuf> {
        self.show_rfd(&self.filters)
    }

    /// Shows the picker and waits for it: `None` when the player backed out, or when the desktop
    /// has nothing to pick with (see [`can_pick`]).
    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn show(self) -> Option<PathBuf> {
        let filters = linux::both_cases(&self.filters);
        if linux::portal_picks_files() {
            return self.show_rfd(&filters);
        }
        let start = linux::start_of(&self);
        let mut command = if linux::on_path("zenity") {
            linux::zenity(&self, &start, &filters)
        } else if linux::on_path("kdialog") {
            linux::kdialog(&self, &start, &filters)
        } else {
            eprintln!(
                "[launcher] {}: no file picker could be shown. The desktop's portal has no file chooser, and neither \
                 zenity nor kdialog is installed.",
                self.title
            );
            return None;
        };
        let out = command.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\n', '\r']).to_string();
        (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
    }
}

/// Whether a file picker can be shown at all. Always on Windows and macOS; on Linux, where the
/// desktop's portal picks files or `zenity` or `kdialog` is installed.
pub fn can_pick() -> bool {
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        linux::portal_picks_files() || linux::on_path("zenity") || linux::on_path("kdialog")
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        true
    }
}

/// How a message box looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

/// The buttons a message box has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buttons {
    Ok,
    OkCancel,
    YesNoCancel,
}

/// The button the player pressed (closing the box is Cancel, or Ok where it has only Ok).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Ok,
    Yes,
    No,
    Cancel,
}

impl From<rfd::MessageDialogResult> for Answer {
    fn from(result: rfd::MessageDialogResult) -> Answer {
        match result {
            rfd::MessageDialogResult::Ok => Answer::Ok,
            rfd::MessageDialogResult::Yes => Answer::Yes,
            rfd::MessageDialogResult::No => Answer::No,
            rfd::MessageDialogResult::Cancel | rfd::MessageDialogResult::Custom(_) => Answer::Cancel,
        }
    }
}

fn rfd_message(level: Level, title: &str, text: &str, buttons: Buttons) -> Answer {
    rfd::MessageDialog::new()
        .set_title(title)
        .set_level(match level {
            Level::Info => rfd::MessageLevel::Info,
            Level::Error => rfd::MessageLevel::Error,
        })
        .set_description(text)
        .set_buttons(match buttons {
            Buttons::Ok => rfd::MessageButtons::Ok,
            Buttons::OkCancel => rfd::MessageButtons::OkCancel,
            Buttons::YesNoCancel => rfd::MessageButtons::YesNoCancel,
        })
        .show()
        .into()
}

/// Shows the system's message box and waits for the answer. `None` when no box could be shown:
/// on Linux without `zenity` and `kdialog` (a Flatpak, a KDE without `zenity`'s package, a
/// tiling Wayland desktop). Nobody was asked then, and the caller must not take it as Cancel.
pub fn message(level: Level, title: &str, text: &str, buttons: Buttons) -> Option<Answer> {
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if linux::on_path("zenity") {
            Some(rfd_message(level, title, text, buttons))
        } else if linux::on_path("kdialog") {
            let status = std::process::Command::new("kdialog")
                .args(linux::kdialog_message(level, title, text, buttons))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .ok()?;
            linux::kdialog_answer(status.code(), buttons)
        } else {
            None
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        Some(rfd_message(level, title, text, buttons))
    }
}

/// Opens a folder or a link with the desktop's program for it: `xdg-open`, or GLib's `gio open`
/// where `xdg-utils` is not installed. The program is waited for on a thread of its own, so it
/// does not stay behind as a zombie process for every click, and nothing waits for it here
/// (`xdg-open` can last as long as the program it opened).
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn open(target: &std::ffi::OsStr) -> std::io::Result<()> {
    use std::process::Command;
    let child = match Command::new("xdg-open").arg(target).spawn() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Command::new("gio").arg("open").arg(target).spawn().map_err(|_| e),
        other => other,
    }?;
    let mut child = child;
    // Where no thread can be started the program is still opened; it is only not waited for.
    let _ = std::thread::Builder::new().name("open".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
mod linux {
    use super::{Answer, Buttons, FileAsk, Kind, Level};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// Whether a program of this name is on `PATH`.
    pub fn on_path(name: &str) -> bool {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    }

    /// Whether the desktop's portal (xdg-desktop-portal) is installed with a part that picks
    /// files, which not every desktop's has: Hyprland's and Sway's, for two, leave it to GTK's
    /// beside them where that is installed. Inside a Flatpak the portal is the only way out of
    /// the sandbox, and its files are not visible there, so it is taken to be there.
    pub fn portal_picks_files() -> bool {
        if Path::new("/.flatpak-info").is_file() {
            return true;
        }
        let dirs = std::env::var_os("XDG_DATA_DIRS").filter(|dirs| !dirs.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        // Steam's runtime container shows the system's own files under `/run/host`.
        let dirs: Vec<PathBuf> = std::env::split_paths(&dirs)
            .chain(["/usr/share", "/run/host/usr/share", "/run/host/usr/local/share"].map(PathBuf::from))
            .collect();
        portal_in(&dirs)
    }

    pub fn portal_in(dirs: &[PathBuf]) -> bool {
        let service = dirs.iter().any(|dir| dir.join("dbus-1/services/org.freedesktop.portal.Desktop.service").is_file());
        let parts = dirs.iter().filter_map(|dir| std::fs::read_dir(dir.join("xdg-desktop-portal/portals")).ok()).flatten().flatten();
        service && parts.into_iter().any(|part| std::fs::read_to_string(part.path()).is_ok_and(|text| text.contains("org.freedesktop.impl.portal.FileChooser")))
    }

    /// The filters with each extension in capitals too: GTK's picker matches the patterns
    /// letter for letter, and a disc image is as often `GAME.WBFS` as `game.wbfs`.
    pub fn both_cases(filters: &[(String, Vec<String>)]) -> Vec<(String, Vec<String>)> {
        filters
            .iter()
            .map(|(name, extensions)| {
                let mut both = Vec::new();
                for extension in extensions {
                    for e in [extension.clone(), extension.to_ascii_uppercase()] {
                        if !both.contains(&e) {
                            both.push(e);
                        }
                    }
                }
                (name.clone(), both)
            })
            .collect()
    }

    /// A filter's patterns for `zenity` and `kdialog`: `*.bin *.BIN`, and `*` (not `*.*`, which
    /// would hide files with no extension) for every file.
    fn patterns(extensions: &[String]) -> String {
        extensions.iter().map(|e| if e == "*" || e.is_empty() { "*".to_string() } else { format!("*.{e}") }).collect::<Vec<_>>().join(" ")
    }

    /// Where `zenity` and `kdialog` open: the folder asked for, else the home folder, with the
    /// new file's name for a save.
    pub fn start_of(ask: &FileAsk) -> PathBuf {
        let dir = ask
            .directory
            .clone()
            .filter(|dir| dir.is_dir())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute()))
            .unwrap_or_else(|| PathBuf::from("/"));
        match &ask.kind {
            Kind::Save(name) => dir.join(name),
            _ => dir,
        }
    }

    pub fn zenity_args(ask: &FileAsk, start: &Path, filters: &[(String, Vec<String>)]) -> Vec<String> {
        let mut args = vec!["--file-selection".to_string(), format!("--title={}", ask.title)];
        match &ask.kind {
            // The ending slash opens the folder itself rather than choosing it in its parent.
            Kind::File | Kind::Folder => args.push(format!("--filename={}/", start.display())),
            // `--confirm-overwrite` is what older zenity needs to ask before replacing a file;
            // newer zenity always asks and only ignores it.
            Kind::Save(_) => args.extend(["--save".to_string(), "--confirm-overwrite".to_string(), format!("--filename={}", start.display())]),
        }
        if ask.kind == Kind::Folder {
            args.push("--directory".to_string());
        }
        for (name, extensions) in filters {
            args.push(format!("--file-filter={name} | {}", patterns(extensions)));
        }
        args
    }

    pub fn zenity(ask: &FileAsk, start: &Path, filters: &[(String, Vec<String>)]) -> Command {
        let mut command = Command::new("zenity");
        command.args(zenity_args(ask, start, filters));
        command
    }

    pub fn kdialog_args(ask: &FileAsk, start: &Path, filters: &[(String, Vec<String>)]) -> Vec<String> {
        let mut args = vec!["--title".to_string(), ask.title.clone()];
        args.push(
            match ask.kind {
                Kind::File => "--getopenfilename",
                Kind::Folder => "--getexistingdirectory",
                Kind::Save(_) => "--getsavefilename",
            }
            .to_string(),
        );
        args.push(start.display().to_string());
        if ask.kind != Kind::Folder && !filters.is_empty() {
            // KDE's filters: `patterns|name`, one to a line.
            args.push(filters.iter().map(|(name, extensions)| format!("{}|{name}", patterns(extensions))).collect::<Vec<_>>().join("\n"));
        }
        args
    }

    pub fn kdialog(ask: &FileAsk, start: &Path, filters: &[(String, Vec<String>)]) -> Command {
        let mut command = Command::new("kdialog");
        command.args(kdialog_args(ask, start, filters));
        command
    }

    /// `kdialog`'s arguments for a message box. Its buttons are labelled the way the launcher's
    /// texts name them.
    pub fn kdialog_message(level: Level, title: &str, text: &str, buttons: Buttons) -> Vec<String> {
        let mut args = vec!["--title".to_string(), title.to_string()];
        match (buttons, level) {
            (Buttons::Ok, Level::Error) => args.extend(["--error".to_string(), text.to_string()]),
            (Buttons::Ok, Level::Info) => args.extend(["--msgbox".to_string(), text.to_string()]),
            (Buttons::OkCancel, _) => {
                args.extend(["--yesno".to_string(), text.to_string(), "--yes-label".to_string(), "OK".to_string(), "--no-label".to_string(), "Cancel".to_string()])
            }
            (Buttons::YesNoCancel, _) => args.extend(["--yesnocancel".to_string(), text.to_string()]),
        }
        args
    }

    /// The button pressed, from `kdialog`'s exit code: 0 for Yes or OK, 1 for No (Cancel in a
    /// box with OK and Cancel), 2 for Cancel. Anything else (no code at all where it could not
    /// reach the screen) means no box was shown.
    pub fn kdialog_answer(code: Option<i32>, buttons: Buttons) -> Option<Answer> {
        match (buttons, code?) {
            (Buttons::Ok, 0..=2) => Some(Answer::Ok),
            (Buttons::OkCancel, 0) => Some(Answer::Ok),
            (Buttons::OkCancel, 1 | 2) => Some(Answer::Cancel),
            (Buttons::YesNoCancel, 0) => Some(Answer::Yes),
            (Buttons::YesNoCancel, 1) => Some(Answer::No),
            (Buttons::YesNoCancel, 2) => Some(Answer::Cancel),
            _ => None,
        }
    }
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::linux::*;
    use super::*;
    use std::path::Path;

    #[test]
    fn the_portal_is_asked_only_where_a_part_of_it_picks_files() {
        let dir = std::env::temp_dir().join(format!("sb4-launcher-portal-{}", std::process::id()));
        let (services, parts) = (dir.join("dbus-1/services"), dir.join("xdg-desktop-portal/portals"));
        std::fs::create_dir_all(&services).unwrap();
        std::fs::create_dir_all(&parts).unwrap();
        let there = || portal_in(std::slice::from_ref(&dir));
        std::fs::write(parts.join("gtk.portal"), "[portal]\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n").unwrap();
        // A part that picks files is nothing without the portal itself.
        assert!(!there());
        std::fs::write(services.join("org.freedesktop.portal.Desktop.service"), "").unwrap();
        std::fs::write(parts.join("gtk.portal"), "[portal]\nInterfaces=org.freedesktop.impl.portal.Screenshot;\n").unwrap();
        assert!(!there());
        std::fs::write(parts.join("kde.portal"), "[portal]\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n").unwrap();
        assert!(there());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn filters_match_capitals_and_every_file_means_files_without_an_extension_too() {
        let ask = FileAsk::file("Choose your disc image").filter("Disc images", &["wbfs", "iso"]).filter("All files", &["*"]);
        let filters = both_cases(&ask.filters);
        assert_eq!(filters[0].1, ["wbfs", "WBFS", "iso", "ISO"]);
        assert_eq!(filters[1].1, ["*"]);
        let zenity = zenity_args(&ask, Path::new("/home/user/Games"), &filters);
        assert!(zenity.contains(&"--file-filter=Disc images | *.wbfs *.WBFS *.iso *.ISO".to_string()), "{zenity:?}");
        assert!(zenity.contains(&"--file-filter=All files | *".to_string()), "{zenity:?}");
        assert!(zenity.contains(&"--filename=/home/user/Games/".to_string()), "{zenity:?}");
        let kdialog = kdialog_args(&ask, Path::new("/home/user/Games"), &filters);
        assert_eq!(kdialog, ["--title", "Choose your disc image", "--getopenfilename", "/home/user/Games", "*.wbfs *.WBFS *.iso *.ISO|Disc images\n*|All files"]);
    }

    #[test]
    fn folders_and_saves_are_asked_for_as_such() {
        let folder = FileAsk::folder("Choose your extracted game folder");
        let zenity = zenity_args(&folder, Path::new("/games"), &[]);
        assert!(zenity.contains(&"--directory".to_string()), "{zenity:?}");
        assert_eq!(kdialog_args(&folder, Path::new("/games"), &[]), ["--title", "Choose your extracted game folder", "--getexistingdirectory", "/games"]);
        let save = FileAsk::save("Export your save", "GameData.bin").directory(Some(std::env::temp_dir()));
        let start = start_of(&save);
        assert_eq!(start, std::env::temp_dir().join("GameData.bin"));
        let zenity = zenity_args(&save, &start, &[]);
        assert!(zenity.contains(&"--save".to_string()) && zenity.contains(&format!("--filename={}", start.display())), "{zenity:?}");
        assert_eq!(kdialog_args(&save, &start, &[])[2], "--getsavefilename");
    }

    #[test]
    fn kdialog_answers_are_the_buttons_pressed_and_no_box_is_not_cancel() {
        assert_eq!(kdialog_answer(Some(0), Buttons::YesNoCancel), Some(Answer::Yes));
        assert_eq!(kdialog_answer(Some(1), Buttons::YesNoCancel), Some(Answer::No));
        assert_eq!(kdialog_answer(Some(2), Buttons::YesNoCancel), Some(Answer::Cancel));
        assert_eq!(kdialog_answer(Some(0), Buttons::OkCancel), Some(Answer::Ok));
        assert_eq!(kdialog_answer(Some(1), Buttons::OkCancel), Some(Answer::Cancel));
        assert_eq!(kdialog_answer(Some(0), Buttons::Ok), Some(Answer::Ok));
        // Killed before it could show anything, or failing to start.
        assert_eq!(kdialog_answer(None, Buttons::YesNoCancel), None);
        assert_eq!(kdialog_answer(Some(254), Buttons::Ok), None);
        let args = kdialog_message(Level::Info, "FaceShip", "Yes: choose the folder.", Buttons::YesNoCancel);
        assert_eq!(args, ["--title", "FaceShip", "--yesnocancel", "Yes: choose the folder."]);
        assert_eq!(kdialog_message(Level::Error, "FaceShip", "Broken.", Buttons::Ok)[2], "--error");
    }
}
