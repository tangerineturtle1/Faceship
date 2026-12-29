//! The app the launcher is the screen of, where it is one's: on Android what only the system
//! gives out (its file picker, its message boxes, another activity to play in) is asked of the
//! app's Java side, through one call by name with texts in and a text out ([`Calls`]). What is
//! said over it is put into words and taken apart here, so that it can be tried without a phone;
//! `android/front` carries the calls over, and `LauncherHost.kt` answers them.
//!
//! The app's folder (`home`) holds everything: the game (`extracted`), the saves (`nand`), the HD
//! texture pack (`hd/pack`), a graphics driver of the player's own (`driver`), the settings
//! (`sb4-recomp`), and `import`, where a game bundle copied in over USB is looked for.
//!
//! The game files and the HD texture pack may be in a folder of the player's own instead (its
//! `extracted` and `hd/pack`), which more than one copy of the app can read: the app reads it by
//! its path, with Android's "All files access". The saves and the rest stay in `home`.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// One call to the app: its name, its texts, and the text it answers. `Err` where the app could
/// not do it, with why.
pub trait Calls: Send + Sync {
    fn call(&self, what: &str, args: &[&str]) -> Result<String, String>;
}

/// The app, as the launcher asks things of it. A copy is the same app.
#[derive(Clone)]
pub struct Host {
    home: PathBuf,
    calls: Arc<dyn Calls>,
    /// The game's folder, where it is not the one in `home` (a test's own).
    game: Option<PathBuf>,
    /// The player's own folder the game files and HD texture pack are read from, if any.
    shared: Option<PathBuf>,
}

/// The game files' folder in the app's folder, or in a folder of the player's own.
pub const GAME_FILES: &str = "extracted";

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("home", &self.home).finish_non_exhaustive()
    }
}

/// What the player is to pick with the system's file picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Opened where it is: an image is gigabytes, and is never copied.
    DiscImage,
    /// These are small, or are unpacked from: a copy is made, which has a path.
    KeyFile,
    SaveFile,
    ModArchive,
    Driver,
}

impl Pick {
    fn name(self) -> &'static str {
        match self {
            Pick::DiscImage => "disc",
            Pick::KeyFile => "key",
            Pick::SaveFile => "save",
            Pick::ModArchive => "mod",
            Pick::Driver => "driver",
        }
    }
}

/// What came of asking the player for a folder of their own to read the game from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderPick {
    Chosen(PathBuf),
    /// The player backed out.
    Nothing,
    /// Android's "All files access" was not given, so the app could not read it by its path.
    NoAccess,
    /// A folder of another app's (a cloud drive's), which has no path.
    NotLocal,
}

impl FolderPick {
    /// `folder:<path>`, `no_access`, `not_local`, or nothing where the player backed out.
    fn parse(answer: &str) -> Result<FolderPick, String> {
        match answer {
            "" => Ok(FolderPick::Nothing),
            "no_access" => Ok(FolderPick::NoAccess),
            "not_local" => Ok(FolderPick::NotLocal),
            _ => match answer.strip_prefix("folder:").filter(|path| !path.is_empty()) {
                Some(path) => Ok(FolderPick::Chosen(PathBuf::from(path))),
                None => Err(format!("the folder picker's answer was not understood ({answer})")),
            },
        }
    }
}

/// The folder of the player's own that `picked` stands for: the one that holds `extracted` and
/// `hd/pack`. A game files folder named `extracted` itself stands for the one it is in; another
/// that holds the game files itself would leave nowhere for the HD texture pack.
pub fn shared_folder(picked: &Path) -> Result<PathBuf, &'static str> {
    if std::fs::read_dir(picked).is_err() {
        return Err("This app can't read the folder. Allow it All files access in Android's settings, or choose another.");
    }
    if !picked.join("sys").join("main.dol").is_file() {
        return Ok(picked.to_path_buf());
    }
    match picked.parent() {
        Some(parent) if picked.file_name().is_some_and(|name| name == GAME_FILES) => Ok(parent.to_path_buf()),
        _ => Err("This folder holds the game files themselves. Put them in a folder named extracted inside the folder you choose, as a game bundle has them, and choose that one."),
    }
}

/// What was picked.
#[derive(Debug)]
pub enum Picked {
    /// A copy, or a file that can be opened by its path.
    At(PathBuf),
    /// Opened by the system, and its name.
    Open(File, String),
}

impl Picked {
    /// `path:<path>`, `fd:<number>:<name>`, or nothing where the player backed out.
    fn parse(answer: &str) -> Result<Option<Picked>, String> {
        if answer.is_empty() {
            return Ok(None);
        }
        if let Some(path) = answer.strip_prefix("path:") {
            return Ok(Some(Picked::At(PathBuf::from(path))));
        }
        #[cfg(unix)]
        if let Some((number, name)) = answer.strip_prefix("fd:").and_then(|rest| rest.split_once(':'))
            && let Ok(number) = number.parse::<i32>()
            && number >= 0
        {
            use std::os::fd::FromRawFd;
            // SAFETY: the app has let go of this descriptor to hand it over, and says it once.
            return Ok(Some(Picked::Open(unsafe { File::from_raw_fd(number) }, name.to_string())));
        }
        Err(format!("the file picker's answer was not understood ({answer})"))
    }

    /// Its file name.
    pub fn name(&self) -> String {
        match self {
            Picked::At(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Picked::Open(_, name) => name.clone(),
        }
    }
}

/// The game's program: a library the app loads, made from the player's own disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    Ready(PathBuf),
    Missing,
    /// It is there and cannot be loaded, and why in a sentence.
    Unusable(&'static str),
}

impl Program {
    /// `ready:<path>`, `missing` or `unusable:<reason>`.
    fn parse(answer: &str) -> Program {
        if let Some(path) = answer.strip_prefix("ready:") {
            return Program::Ready(PathBuf::from(path));
        }
        match answer.strip_prefix("unusable:") {
            None => Program::Missing,
            Some("Mismatch") => Program::Unusable("The game program was built for another version of this app: make your game bundle again."),
            Some("LinkFailed") => Program::Unusable("The game program could not be started here: make your game bundle again."),
            Some("NoSdlMain" | "NotElf" | "Not64Bit" | "WrongArchitecture") => Program::Unusable("The game program is not one for this device: make your game bundle again."),
            Some(_) => Program::Unusable("The game program can't be read: import your game bundle again."),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Program::Ready(_))
    }
}

/// How the game is to be started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Draw with the device's own graphics driver, though the player has put another there.
    pub system_driver: bool,
    /// More arguments for the game.
    pub args: Vec<String>,
}

/// The import of a game bundle (the game's files, its program, and the HD texture pack), or of
/// the program by itself: what it is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Import {
    /// None is under way: none was asked for, or the player picked no file.
    Idle,
    /// The system's file picker is up.
    Picking,
    Running { step: Step, done: u64, total: u64 },
    /// It is in place, with the HD texture pack or without.
    Done { hd: bool },
    /// It was the game's program by itself, and is in place.
    ProgramDone,
    /// Stopped by the player: nothing was changed.
    Stopped,
    /// It failed and nothing was changed: why, in a sentence.
    Failed(String),
}

/// What an import does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Checking,
    /// Counted in bytes.
    Unpacking,
    /// It can't be stopped now.
    Finishing,
    /// What a stopped one had unpacked is removed.
    CleaningUp,
}

impl Import {
    /// `idle`, `picking`, `running:<step>:<done>:<total>`, `done:<hd, 0 or 1, or program>`, `stopped` or
    /// `failed:<problem>` with the problem's own numbers after it.
    fn parse(answer: &str) -> Import {
        let mut parts = answer.split(':');
        match parts.next().unwrap_or_default() {
            "picking" => Import::Picking,
            "running" => {
                let step = match parts.next().unwrap_or_default() {
                    "Unpacking" => Step::Unpacking,
                    "Finishing" => Step::Finishing,
                    "CleaningUp" => Step::CleaningUp,
                    _ => Step::Checking,
                };
                let mut number = || parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                Import::Running { step, done: number(), total: number() }
            }
            "done" => match parts.next() {
                Some("program") => Import::ProgramDone,
                hd => Import::Done { hd: hd == Some("1") },
            },
            "stopped" => Import::Stopped,
            "failed" => {
                let problem = parts.next().unwrap_or_default();
                let numbers: Vec<u64> = parts.filter_map(|n| n.parse().ok()).collect();
                Import::Failed(bundle_problem(problem, &numbers))
            }
            _ => Import::Idle,
        }
    }

    /// What it is at, in words.
    pub fn said(&self) -> String {
        match self {
            Import::Running { step: Step::Unpacking, done, total } => format!("Unpacking your game: {} of {} MB", done / 1_000_000, total / 1_000_000),
            Import::Running { step: Step::Checking, .. } => "Checking the game bundle...".into(),
            Import::Running { step: Step::Finishing, .. } => "Moving the files into place...".into(),
            Import::Running { step: Step::CleaningUp, .. } => "Removing what was unpacked...".into(),
            _ => String::new(),
        }
    }
}

/// Why a game bundle was not imported (`GameBundle.kt`'s `BundleProblem`, by name), in a sentence.
fn bundle_problem(problem: &str, numbers: &[u64]) -> String {
    let gigabytes = |i: usize| numbers.get(i).copied().unwrap_or(0) as f64 / 1e9;
    match problem {
        "CantRead" => "The file couldn't be read.",
        "NotAZip" => "It isn't a whole zip file: it may be damaged, or still being copied.",
        "Unsupported" => "It is a zip this app can't read. Make the game bundle again.",
        "NoManifest" => "It isn't a game bundle. Make one on your computer first.",
        "BadManifest" | "NoGameFiles" | "NoHdManifest" | "NoLibrary" => "The game bundle isn't whole. Make it again.",
        "NewerFormat" => "The game bundle was made for a newer version of this app: update the app first.",
        "ContractMismatch" => "The game program in it was built for another version of this app. Make the game bundle again.",
        "UnsafePath" | "TooLarge" => "It isn't a game bundle the app can trust, so nothing was unpacked.",
        "NoSpace" => return crate::extract::no_room(gigabytes(0), gigabytes(1)),
        "LibraryChecksum" | "Damaged" => "The game bundle is damaged: copy it to this device again.",
        "LibraryUnusable" => "The game program in it can't run on this device. Make the game bundle again.",
        "CantSave" => "The files couldn't be written. Is the storage full?",
        _ => "Something went wrong as it was read.",
    }
    .into()
}

/// What the game's end is told as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// By itself, or closed by the player.
    Closed,
    /// To be started again: Restart Game, in the game's own menu.
    Restart,
    /// It failed, and how in a sentence.
    Failed(String),
}

impl End {
    /// Nothing where it ended well, else `<reason>:<status>`, the reason as Android names it.
    fn parse(answer: &str) -> End {
        let (reason, status) = answer.split_once(':').unwrap_or((answer, ""));
        End::Failed(match reason {
            "" => return End::Closed,
            _ if status.parse() == Ok(sb4_settings::RESTART_EXIT_CODE) => return End::Restart,
            "crash_native" if !status.is_empty() => format!("The game crashed (signal {status})"),
            "crash" | "crash_native" => "The game crashed".into(),
            "anr" => "The game stopped answering, and Android closed it.".into(),
            "low_memory" => "Android closed the game to free memory.".into(),
            _ => format!("Exit code {status}"),
        })
    }
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

impl Host {
    pub fn new(home: PathBuf, calls: Arc<dyn Calls>) -> Host {
        Host { home, calls, game: None, shared: None }
    }

    /// The same, with the game files and HD texture pack read from `folder` of the player's own,
    /// or from the app's folder again where it is none.
    pub fn with_shared(mut self, folder: Option<PathBuf>) -> Host {
        self.game = folder.as_ref().map(|folder| folder.join(GAME_FILES));
        self.shared = folder;
        self
    }

    /// The player's own folder the game is read from, where it is not the app's.
    pub fn shared(&self) -> Option<&Path> {
        self.shared.as_deref()
    }

    /// The same, with the game in another folder.
    pub fn with_game(mut self, game: PathBuf) -> Host {
        self.game = Some(game);
        self
    }

    /// The app's own folder.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Where the game's files are, or are to be.
    pub fn game_folder(&self) -> PathBuf {
        self.game.clone().unwrap_or_else(|| self.home.join("extracted"))
    }

    /// Where the game keeps its saves.
    pub fn nand(&self) -> PathBuf {
        self.home.join("nand")
    }

    /// The finished HD texture pack, where there is one: the shared folder's where it has one,
    /// as the app tells the game.
    pub fn hd_pack(&self) -> Option<PathBuf> {
        let shared = self.shared.as_deref().map(sb4_hd::pack_dir_in_checkout).filter(|dir| dir.is_dir());
        Some(shared.unwrap_or_else(|| sb4_hd::pack_dir_in_checkout(&self.home))).filter(|dir| sb4_hd::is_complete(dir))
    }

    /// What the game wrote as it ran.
    pub fn game_log(&self) -> PathBuf {
        self.home.join("game.log")
    }

    /// Where a graphics driver of the player's own is put.
    pub fn driver_folder(&self) -> PathBuf {
        self.home.join("driver")
    }

    /// The call that cannot fail but by the app's own fault: what went wrong is written down, and
    /// the answer is nothing.
    fn told(&self, what: &str, args: &[&str]) -> String {
        self.calls.call(what, args).unwrap_or_else(|why| {
            eprintln!("[app] {what}: {why}");
            String::new()
        })
    }

    /// Shows the system's message box and waits for its answer: the button pressed (three at
    /// most), or `None` for Back. For before the launcher can draw anything itself.
    pub fn ask(&self, title: &str, text: &str, buttons: &[&str]) -> Option<usize> {
        let mut args = vec![title, text];
        args.extend(buttons);
        self.told("ask", &args).parse().ok().filter(|&i| i < buttons.len())
    }

    /// Shows how far something is in the system's own box, with a button named `stop`, until
    /// [`Host::progress_ended`]. False once that button was pressed.
    pub fn progress(&self, text: &str, done: u64, total: u64, stop: &str) -> bool {
        self.told("progress", &[text, &done.to_string(), &total.to_string(), stop]) != "stop"
    }

    pub fn progress_ended(&self) {
        self.told("progress_ended", &[]);
    }

    /// The system's file picker, waited for: `None` where the player backed out.
    pub fn pick(&self, what: Pick) -> Result<Option<Picked>, String> {
        Picked::parse(&self.calls.call("pick", &[what.name()])?)
    }

    /// Asks the player where to save a copy of `file`, named `name` unless they say otherwise, and
    /// saves it there. False where they backed out.
    pub fn save_as(&self, file: &Path, name: &str) -> Result<bool, String> {
        Ok(!self.calls.call("save", &[&file.to_string_lossy(), name])?.is_empty())
    }

    /// Offers `file` to the player's other apps, to send it on.
    pub fn share(&self, file: &Path) -> Result<(), String> {
        self.calls.call("share", &[&file.to_string_lossy()]).map(drop)
    }

    /// Starts importing a game bundle: the one waiting in the `import` folder, else the one the
    /// player picks. Its game files and HD texture pack go to the shared folder, where there is
    /// one. Followed with [`Host::import`].
    pub fn start_import(&self) {
        self.told("import", &[&self.shared_said()]);
    }

    /// Asks the player for a folder of their own to read the game from: Android's "All files
    /// access" first, where it is not given yet, then the system's folder picker.
    pub fn pick_game_folder(&self) -> Result<FolderPick, String> {
        FolderPick::parse(&self.calls.call("game_folder", &[])?)
    }

    /// The shared folder, as the app is told it: nothing for the app's own.
    fn shared_said(&self) -> String {
        self.shared.as_deref().map(|folder| folder.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// How the import does. One that has ended is told of once.
    pub fn import(&self) -> Import {
        Import::parse(&self.told("import_state", &[]))
    }

    pub fn stop_import(&self) {
        self.told("import_stop", &[]);
    }

    pub fn program(&self) -> Program {
        Program::parse(&self.told("program", &[]))
    }

    /// Starts the game, over the launcher.
    pub fn play(&self, run: &Run) -> Result<(), String> {
        let shared = self.shared_said();
        let mut args = vec![flag(run.system_driver), &shared];
        args.extend(run.args.iter().map(String::as_str));
        self.calls.call("play", &args).map(drop)
    }

    /// Brings the running game back over the launcher.
    pub fn show_game(&self) {
        self.told("show_game", &[]);
    }

    /// Whether the game's process is there.
    pub fn playing(&self) -> bool {
        self.told("playing", &[]) == "1"
    }

    /// How the game that was started at `since` ended.
    pub fn end(&self, since: SystemTime) -> End {
        let since = since.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis().to_string();
        End::parse(&self.told("ended", &[&since]))
    }

    /// When the game was started whose end was never asked for ([`Host::end`]): the launcher's own
    /// process went while it ran, as Android lets the ones behind a game go first.
    pub fn left_playing(&self) -> Option<SystemTime> {
        let since = self.told("left_playing", &[]).parse().ok()?;
        SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(since))
    }

    /// Shows the licences of what the app is made with, under `title`.
    pub fn show_licences(&self, title: &str) {
        self.told("licences", &[title]);
    }
}

/// An app that is not one, for tests, and for the launcher's phone version on a PC
/// (`--app-home`): there is nothing to pick, and the game is not started.
#[cfg(any(test, feature = "sdl-window"))]
#[derive(Default)]
pub struct Pretend {
    /// What each call answers, by its name; any other answers nothing.
    pub answers: std::sync::Mutex<std::collections::HashMap<String, Result<String, String>>>,
    /// The calls made, with their texts.
    pub made: std::sync::Mutex<Vec<(String, Vec<String>)>>,
}

#[cfg(any(test, feature = "sdl-window"))]
impl Pretend {
    pub fn answer(&self, what: &str, answer: &str) {
        self.answers.lock().unwrap().insert(what.into(), Ok(answer.into()));
    }

    pub fn fail(&self, what: &str, why: &str) {
        self.answers.lock().unwrap().insert(what.into(), Err(why.into()));
    }

    /// The texts of each call named `what`, in order.
    pub fn calls(&self, what: &str) -> Vec<Vec<String>> {
        self.made.lock().unwrap().iter().filter(|(name, _)| name == what).map(|(_, args)| args.clone()).collect()
    }
}

#[cfg(any(test, feature = "sdl-window"))]
impl Calls for Pretend {
    fn call(&self, what: &str, args: &[&str]) -> Result<String, String> {
        self.made.lock().unwrap().push((what.into(), args.iter().map(|a| a.to_string()).collect()));
        self.answers.lock().unwrap().get(what).cloned().unwrap_or_else(|| Ok(String::new()))
    }
}

/// The program an answer of the app's tells of, and the import, for the tests of the screens.
#[cfg(test)]
pub(crate) fn tests_program(answer: &str) -> Program {
    Program::parse(answer)
}

#[cfg(test)]
pub(crate) fn tests_import(answer: &str) -> Import {
    Import::parse(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretend() -> (Host, Arc<Pretend>) {
        let calls = Arc::new(Pretend::default());
        (Host::new(PathBuf::from("home"), calls.clone()), calls)
    }

    #[test]
    fn the_apps_answers_are_taken_apart() {
        assert_eq!(Program::parse("missing"), Program::Missing);
        assert_eq!(Program::parse(""), Program::Missing);
        // (A path has colons of its own on Windows, and may on Android.)
        assert_eq!(Program::parse("ready:/data/user/0/a:b/libmain.so"), Program::Ready("/data/user/0/a:b/libmain.so".into()));
        assert!(matches!(Program::parse("unusable:Mismatch"), Program::Unusable(why) if why.contains("another version of this app")));
        assert!(matches!(Program::parse("unusable:SomethingNew"), Program::Unusable(_)));

        assert_eq!(Import::parse("idle"), Import::Idle);
        assert_eq!(Import::parse(""), Import::Idle);
        assert_eq!(Import::parse("picking"), Import::Picking);
        assert_eq!(Import::parse("running:Unpacking:12000000:34000000"), Import::Running { step: Step::Unpacking, done: 12_000_000, total: 34_000_000 });
        assert_eq!(Import::parse("running:Unpacking:12000000:34000000").said(), "Unpacking your game: 12 of 34 MB");
        assert_eq!(Import::parse("running:Finishing"), Import::Running { step: Step::Finishing, done: 0, total: 0 });
        assert_eq!(Import::parse("done:1"), Import::Done { hd: true });
        assert_eq!(Import::parse("done:0"), Import::Done { hd: false });
        assert_eq!(
            Import::parse("failed:NoSpace:3500000000:1200000000"),
            Import::Failed("There isn't enough free space for the game: it needs 3.5 GB, and 1.2 GB is free.".into())
        );
        assert!(matches!(Import::parse("failed:NotOneOfThese"), Import::Failed(why) if !why.is_empty()));

        assert_eq!(End::parse(""), End::Closed);
        assert_eq!(End::parse("other:64"), End::Restart);
        assert_eq!(End::parse("crash_native:11"), End::Failed("The game crashed (signal 11)".into()));
        assert_eq!(End::parse("exit:1"), End::Failed("Exit code 1".into()));
    }

    /// The problems the app has names for, as `GameBundle.kt` lists them: each is said in words of
    /// its own, and not as something nobody foresaw.
    #[test]
    fn every_problem_the_app_names_has_its_sentence() {
        let source = include_str!("../../android/app/src/main/java/jr/brian/faceship/game/GameBundle.kt");
        let names: Vec<&str> = source
            .lines()
            .filter(|line| line.contains(": BundleProblem"))
            .filter_map(|line| line.trim().strip_prefix("data object ").or(line.trim().strip_prefix("data class ")))
            .map(|rest| rest.split(['(', ' ', ':']).next().unwrap())
            .collect();
        assert!(names.len() > 12, "{names:?}");
        let unforeseen = bundle_problem("", &[]);
        for name in names {
            assert_ne!(bundle_problem(name, &[1, 2]), unforeseen, "{name}");
        }
    }

    #[test]
    fn a_picked_file_is_a_path_or_an_open_file() {
        assert!(Picked::parse("").unwrap().is_none());
        let Some(Picked::At(path)) = Picked::parse("path:/files/tmp/data:1.bin").unwrap() else { panic!("a path") };
        assert_eq!(path, PathBuf::from("/files/tmp/data:1.bin"));
        assert!(Picked::parse("fd:x:disc.rvz").is_err());
        assert!(Picked::parse("something").is_err());
        #[cfg(unix)]
        {
            use std::os::fd::IntoRawFd;
            let path = std::env::temp_dir().join(format!("sb4-launcher-picked-{}", std::process::id()));
            std::fs::write(&path, b"disc").unwrap();
            let number = File::open(&path).unwrap().into_raw_fd();
            let Some(picked) = Picked::parse(&format!("fd:{number}:My: disc.rvz")).unwrap() else { panic!("a file") };
            assert_eq!(picked.name(), "My: disc.rvz");
            let Picked::Open(mut file, _) = picked else { panic!("an open file") };
            let mut text = String::new();
            std::io::Read::read_to_string(&mut file, &mut text).unwrap();
            assert_eq!(text, "disc");
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn what_is_asked_of_the_app_is_what_it_is_given() {
        let (host, calls) = pretend();
        calls.answer("ask", "1");
        assert_eq!(host.ask("Title", "Text", &["One", "Two"]), Some(1));
        assert_eq!(calls.calls("ask"), [["Title", "Text", "One", "Two"]]);
        // Back, and a button that was not there.
        calls.answer("ask", "");
        assert_eq!(host.ask("Title", "Text", &["One"]), None);
        calls.answer("ask", "4");
        assert_eq!(host.ask("Title", "Text", &["One"]), None);
        // What the app cannot do is an error where it matters, and nothing where it does not.
        calls.fail("play", "no activity");
        let run = Run { system_driver: true, args: vec!["--one".into()] };
        assert_eq!(host.play(&run), Err("no activity".into()));
        assert_eq!(calls.calls("play"), [["1", "", "--one"]]);
        calls.fail("playing", "gone");
        assert!(!host.playing());
        assert!(host.progress("Working", 1, 2, "Stop"));
        calls.answer("progress", "stop");
        assert!(!host.progress("Working", 1, 2, "Stop"));
    }

    #[test]
    fn a_folder_of_the_players_own_is_told_to_the_app_and_read_from() {
        let (host, calls) = pretend();
        assert_eq!(host.game_folder(), PathBuf::from("home/extracted"));
        let shared = host.clone().with_shared(Some(PathBuf::from("/storage/emulated/0/FaceShip")));
        assert_eq!(shared.game_folder(), PathBuf::from("/storage/emulated/0/FaceShip/extracted"));
        // The saves stay the app's.
        assert_eq!(shared.nand(), PathBuf::from("home/nand"));
        shared.play(&Run::default()).unwrap();
        shared.start_import();
        host.start_import();
        assert_eq!(calls.calls("play"), [["0", "/storage/emulated/0/FaceShip"]]);
        assert_eq!(calls.calls("import"), [["/storage/emulated/0/FaceShip"], [""]]);
        assert_eq!(shared.with_shared(None).game_folder(), PathBuf::from("home/extracted"));

        assert_eq!(FolderPick::parse(""), Ok(FolderPick::Nothing));
        assert_eq!(FolderPick::parse("no_access"), Ok(FolderPick::NoAccess));
        assert_eq!(FolderPick::parse("not_local"), Ok(FolderPick::NotLocal));
        assert_eq!(FolderPick::parse("folder:/storage/1A2B-3C4D/My: Games"), Ok(FolderPick::Chosen("/storage/1A2B-3C4D/My: Games".into())));
        assert!(FolderPick::parse("folder:").is_err());
        calls.answer("game_folder", "folder:/storage/emulated/0/FaceShip");
        assert_eq!(host.pick_game_folder(), Ok(FolderPick::Chosen("/storage/emulated/0/FaceShip".into())));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sb4-launcher-shared-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_folder_picked_is_the_one_that_holds_the_game_files() {
        let dir = scratch("picked");
        let root = dir.join("FaceShip");
        let game = root.join(GAME_FILES);
        std::fs::create_dir_all(game.join("sys")).unwrap();
        // Empty yet, to be filled by an import.
        assert_eq!(shared_folder(&root), Ok(root.clone()));
        std::fs::write(game.join("sys").join("main.dol"), b"dol").unwrap();
        assert_eq!(shared_folder(&root), Ok(root.clone()));
        // The game files' own folder, named as the app names it.
        assert_eq!(shared_folder(&game), Ok(root.clone()));
        let elsewhere = dir.join("SMG2");
        std::fs::create_dir_all(elsewhere.join("sys")).unwrap();
        std::fs::write(elsewhere.join("sys").join("main.dol"), b"dol").unwrap();
        assert!(shared_folder(&elsewhere).unwrap_err().contains("named extracted"));
        assert!(shared_folder(&dir.join("gone")).unwrap_err().contains("can't read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shared_folders_hd_pack_comes_first() {
        let dir = scratch("hd");
        let home = dir.join("home");
        let shared = dir.join("shared");
        let (_, calls) = pretend();
        let host = Host::new(home.clone(), calls).with_shared(Some(shared.clone()));
        let finish = |root: &Path| {
            let pack = sb4_hd::pack_dir_in_checkout(root);
            std::fs::create_dir_all(&pack).unwrap();
            let manifest = sb4_hd::Manifest { version: sb4_hd::PACK_VERSION, model: "test".into(), textures: 1, versions: Vec::new() };
            std::fs::write(pack.join(sb4_hd::MANIFEST), manifest.to_text()).unwrap();
            pack
        };
        assert_eq!(host.hd_pack(), None);
        let own = finish(&home);
        assert_eq!(host.hd_pack(), Some(own), "none in the shared folder: the app's own");
        std::fs::create_dir_all(sb4_hd::pack_dir_in_checkout(&shared)).unwrap();
        assert_eq!(host.hd_pack(), None, "the shared folder's, unfinished, and not the app's in its place");
        let theirs = finish(&shared);
        assert_eq!(host.hd_pack(), Some(theirs));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
