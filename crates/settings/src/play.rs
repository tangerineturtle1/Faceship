//! How the game is played on a PC: what it does in the background and the language it is in.

use serde::{Deserialize, Serialize};

/// The exit code the game ends with when the player chose Restart Game and the launcher
/// started it (`--from-launcher <its process id>`): the launcher then starts it again.
pub const RESTART_EXIT_CODE: i32 = 64;
/// The option the launcher starts the game with, followed by the launcher's process id, so
/// that the game knows to leave a restart to it (while it is still there).
pub const FROM_LAUNCHER: &str = "--from-launcher";

/// The name of the event the launcher makes for the game it runs, and the game raises when it is
/// to be started again and everything it had to write is on disk: the launcher then starts it
/// again at once, without waiting for the system to be done with the old process (a tenth of a
/// second to half a second, longer the more the graphics card holds). `launcher` is the
/// launcher's process id.
pub fn restart_event_name(launcher: u32) -> String {
    format!("Local\\sb4-restart-{launcher}")
}

/// What the game does while its window is not the one in use (or, in a headset, while the
/// player is in the headset's own menu).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InBackground {
    /// It goes on, with its sound.
    #[default]
    KeepRunning,
    /// It holds still, silent, until the player comes back.
    Pause,
    /// It goes on, silent.
    Mute,
}

impl InBackground {
    pub const ALL: [Self; 3] = [Self::KeepRunning, Self::Pause, Self::Mute];

    pub fn label(self) -> &'static str {
        match self {
            Self::KeepRunning => "Keep running",
            Self::Pause => "Pause",
            Self::Mute => "Mute",
        }
    }
}

/// The language the game is in: the ones the USA disc has, or the one of the system it runs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// The system's, where the disc has it, else English (see [`Language::system`]).
    #[default]
    Automatic,
    English,
    French,
    Spanish,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::Automatic, Self::English, Self::French, Self::Spanish];

    /// Its name, in itself (Automatic's in English, as the look says it in the language shown).
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::English => "English",
            Self::French => "Français",
            Self::Spanish => "Español",
        }
    }

    /// The language it stands for: itself, or for Automatic the system's.
    pub fn resolved(self) -> Self {
        match self {
            Self::Automatic => Self::system(),
            other => other,
        }
    }

    /// The system's language where the disc has it: French for French, Spanish for Spanish and
    /// for the other languages of Spain (Catalan, Galician, Basque), else English. Read once,
    /// as the program starts using it: every text drawn asks.
    pub fn system() -> Self {
        static SYSTEM: std::sync::OnceLock<Language> = std::sync::OnceLock::new();
        *SYSTEM.get_or_init(|| Self::for_tag(&system_tag()))
    }

    /// The disc's language for a language tag such as `fr-CA`, `es_ES.UTF-8` or `ca`.
    pub fn for_tag(tag: &str) -> Self {
        let lang = tag.split(['-', '_', '.', '@']).next().unwrap_or("").to_ascii_lowercase();
        match lang.as_str() {
            "fr" => Self::French,
            "es" | "ca" | "gl" | "eu" => Self::Spanish,
            _ => Self::English,
        }
    }

    /// The console's number for it: what its language setting (`IPL.LNG`) holds.
    pub fn console_code(self) -> u8 {
        match self.resolved() {
            Self::French => 3,
            Self::Spanish => 4,
            Self::English | Self::Automatic => 1,
        }
    }

    /// The folder of the disc's `LocalizeData` the game reads for it.
    pub fn folder(self) -> &'static str {
        match self.resolved() {
            Self::French => "UsFrench",
            Self::Spanish => "UsSpanish",
            Self::English | Self::Automatic => "UsEnglish",
        }
    }
}

/// The system's language as a tag (`es-ES`), empty where it says none. On Windows the user's
/// display language; on macOS the first of the user's preferred languages (an app started from
/// the Finder has no locale variables); elsewhere the locale's variables, as a program started
/// from the desktop has them (`LANGUAGE`'s first entry, as gettext reads it, then `LC_ALL`,
/// `LC_MESSAGES` and `LANG`; `C` and `POSIX` say none).
#[cfg(windows)]
fn system_tag() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut name = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: the buffer is as long as the length given.
    let n = unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), name.as_mut_ptr(), name.len() as i32, 0) };
    if n <= 1 { String::new() } else { String::from_utf16_lossy(&name[..n as usize - 1]) }
}

#[cfg(target_os = "macos")]
fn system_tag() -> String {
    objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|tag| tag.to_string()).unwrap_or_default()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_tag() -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| std::env::var(name).ok()).find(|v| !v.is_empty());
    let none = |v: &str| v == "C" || v.starts_with("C.") || v == "POSIX";
    // gettext reads LANGUAGE first, but not under a C locale, and no locale at all is C.
    if locale.as_deref().is_none_or(none) {
        return String::new();
    }
    let language = std::env::var("LANGUAGE").ok().and_then(|v| v.split(':').next().filter(|s| !s.is_empty()).map(str::to_owned));
    language.or(locale).unwrap_or_default()
}

/// How fast the game's text appears in its talk balloons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSpeed {
    /// Letter by letter, as the game has it.
    #[default]
    Normal,
    /// Twice as fast.
    Fast,
    /// Four times as fast.
    Faster,
    /// All of a page at once.
    Instant,
}

impl TextSpeed {
    pub const ALL: [Self; 4] = [Self::Normal, Self::Fast, Self::Faster, Self::Instant];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Fast => "Fast",
            Self::Faster => "Faster",
            Self::Instant => "Instant",
        }
    }

    /// How many frames' worth a text appears by in each frame; `None`: all of it.
    pub fn steps(self) -> Option<u32> {
        match self {
            Self::Normal => Some(1),
            Self::Fast => Some(2),
            Self::Faster => Some(4),
            Self::Instant => None,
        }
    }
}

/// The speeds fast-forward can run the game at, as multiples of its own.
pub const FAST_FORWARD_SPEEDS: [u32; 4] = [2, 3, 4, 8];

/// The `[play]` table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaySettings {
    /// What the game does while its window is in the background.
    pub in_background: InBackground,
    /// The language the game is in, from its next start.
    pub language: Language,
    /// How many times its own speed the game runs at while the fast-forward input is held
    /// (one of [`FAST_FORWARD_SPEEDS`]).
    pub fast_forward_speed: u32,
    /// How fast the game's text appears.
    pub text_speed: TextSpeed,
}

impl Default for PlaySettings {
    fn default() -> Self {
        PlaySettings { in_background: InBackground::default(), language: Language::default(), fast_forward_speed: 4, text_speed: TextSpeed::default() }
    }
}

impl PlaySettings {
    /// A file from before the automatic language: it says English because that was the only
    /// default, chosen or not, so it takes Automatic, which is English where the system's
    /// language is not on the disc. French and Spanish were chosen, and stay.
    pub(crate) fn from_version_4(&mut self) {
        if self.language == Language::English {
            self.language = Language::Automatic;
        }
    }

    pub fn sanitize(&mut self) {
        if !FAST_FORWARD_SPEEDS.contains(&self.fast_forward_speed) {
            self.fast_forward_speed = Self::default().fast_forward_speed;
        }
    }
}

/// One input that may be bound or not, written in the settings file as a binding is in the
/// bindings tables: its name, or an empty string for "not bound". A name that cannot be read
/// reads as not bound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bound<T>(pub Option<T>);

impl<T: std::fmt::Display> Serialize for Bound<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(bind) => serializer.collect_str(bind),
            None => serializer.serialize_str(""),
        }
    }
}

impl<'de, T: std::str::FromStr> Deserialize<'de> for Bound<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Bound(text.trim().parse().ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn a_file_without_the_table_plays_as_before() {
        let settings = Settings::from_toml("version = 2\n").unwrap();
        assert_eq!(settings.play, PlaySettings::default());
        assert_eq!(settings.play.in_background, InBackground::KeepRunning);
        assert_eq!(settings.play.language, Language::Automatic, "the system's, where the disc has it");
    }

    #[test]
    fn the_table_reads_back_as_written() {
        let mut settings = Settings::default();
        settings.play.in_background = InBackground::Pause;
        settings.play.language = Language::Spanish;
        let text = settings.to_toml().unwrap();
        assert!(text.contains("[play]") && text.contains("in_background = \"pause\"") && text.contains("language = \"spanish\""), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().play, settings.play);
    }

    #[test]
    fn fast_forward_has_a_speed_and_an_input_on_each_device() {
        let settings = Settings::from_toml("version = 2\n").unwrap();
        assert_eq!(settings.play.fast_forward_speed, 4);
        assert_eq!(settings.input.fast_forward_key, Bound(Some(crate::InputBind::Key(crate::Key::Backquote))));
        let left_stick = crate::GamepadBind::Button(crate::PadButton::LeftThumb);
        assert_eq!(settings.input.fast_forward_button, Bound(Some(left_stick)));
        // The default key and button are no action's, in either column.
        assert_eq!(settings.input.keyboard.user_of(crate::InputBind::Key(crate::Key::Backquote)), None);
        assert_eq!(settings.input.gamepad.user_of(left_stick), None);
        // Written as bindings are: a name, or nothing.
        let text = settings.to_toml().unwrap();
        assert!(text.contains("fast_forward_key = \"Backquote\"") && text.contains("fast_forward_button = \"Button:LeftThumb\""), "{text}");
        let changed = text.replace("fast_forward_key = \"Backquote\"", "fast_forward_key = \"Mouse:Extra1\"").replace("fast_forward_button = \"Button:LeftThumb\"", "fast_forward_button = \"Button:Mode\"");
        let read = Settings::from_toml(&changed).unwrap();
        assert_eq!(read.input.fast_forward_key, Bound(Some(crate::InputBind::Mouse(crate::MouseButton::Extra1))));
        assert_eq!(read.input.fast_forward_button, Bound(Some(crate::GamepadBind::Button(crate::PadButton::Mode))));
        assert_eq!(Settings::from_toml(&read.to_toml().unwrap()).unwrap(), read);
        // A file from when the gamepad had none keeps it unbound: a cleared button is written so.
        let before = Settings::from_toml("version = 2\n[input]\nfast_forward_button = \"\"\n").unwrap();
        assert_eq!(before.input.fast_forward_button, Bound(None));
        // A file from before fast-forward whose player had the default key do something:
        // the action keeps it, and fast-forward starts unbound.
        let taken = Settings::from_toml("version = 2\n[input.keyboard]\nc = \"Backquote\"\n").unwrap();
        assert_eq!(taken.input.keyboard.get(crate::Action::C), Some(crate::InputBind::Key(crate::Key::Backquote)));
        assert_eq!(taken.input.fast_forward_key, Bound(None));
        // Unbound, and what cannot be read.
        let none = Settings::from_toml("[input]\nfast_forward_key = \"\"\nfast_forward_button = \"Nonsense\"\n[play]\nfast_forward_speed = 5\n").unwrap();
        assert_eq!((none.input.fast_forward_key, none.input.fast_forward_button), (Bound(None), Bound(None)));
        assert_eq!(none.play.fast_forward_speed, 4, "a speed that is not offered reads as the usual one");
        for speed in FAST_FORWARD_SPEEDS {
            assert_eq!(Settings::from_toml(&format!("[play]\nfast_forward_speed = {speed}\n")).unwrap().play.fast_forward_speed, speed);
        }
    }

    #[test]
    fn text_speeds_are_written_by_name_and_say_how_fast() {
        assert_eq!(Settings::from_toml("version = 2\n").unwrap().play.text_speed, TextSpeed::Normal);
        for (speed, name, steps) in [(TextSpeed::Normal, "normal", Some(1)), (TextSpeed::Fast, "fast", Some(2)), (TextSpeed::Faster, "faster", Some(4)), (TextSpeed::Instant, "instant", None)] {
            let read = Settings::from_toml(&format!("[play]\ntext_speed = \"{name}\"\n")).unwrap();
            assert_eq!(read.play.text_speed, speed);
            assert_eq!(speed.steps(), steps);
            assert!(read.to_toml().unwrap().contains(&format!("text_speed = \"{name}\"")));
        }
    }

    #[test]
    fn languages_have_the_consoles_numbers_and_the_discs_folders() {
        let chosen = [Language::English, Language::French, Language::Spanish];
        assert_eq!(chosen.map(Language::console_code), [1, 3, 4]);
        assert_eq!(chosen.map(Language::folder), ["UsEnglish", "UsFrench", "UsSpanish"]);
        // Automatic stands for one of them.
        assert!(chosen.contains(&Language::Automatic.resolved()));
    }

    #[test]
    fn automatic_takes_the_systems_language_where_the_disc_has_it() {
        for (tag, language) in [
            ("fr-FR", Language::French),
            ("fr_CA.UTF-8", Language::French),
            ("es-ES", Language::Spanish),
            ("es_MX.UTF-8", Language::Spanish),
            ("ca_ES.UTF-8@valencia", Language::Spanish),
            ("gl", Language::Spanish),
            ("eu-ES", Language::Spanish),
            ("en-GB", Language::English),
            ("de_DE.UTF-8", Language::English),
            ("ja-JP", Language::English),
            ("", Language::English),
        ] {
            assert_eq!(Language::for_tag(tag), language, "{tag}");
        }
    }

    #[test]
    fn a_settings_file_without_a_language_is_automatic_and_a_chosen_one_stays() {
        assert_eq!(Settings::from_toml("version = 2\n").unwrap().play.language, Language::Automatic);
        // Before version 5, English was the default written into every file: it takes Automatic.
        let old = |language: &str| Settings::from_toml(&format!("version = 4\n[play]\nlanguage = \"{language}\"\n")).unwrap().play.language;
        assert_eq!(old("english"), Language::Automatic);
        assert_eq!(old("french"), Language::French);
        assert_eq!(old("spanish"), Language::Spanish);
        // From version 5 a chosen English stays.
        let read = Settings::from_toml("version = 5\n[play]\nlanguage = \"english\"\n").unwrap();
        assert_eq!(read.play.language, Language::English);
    }
}
