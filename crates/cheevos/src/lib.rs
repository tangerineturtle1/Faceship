//! RetroAchievements for FaceShip, through rcheevos' `rc_client` (vendored in `rcheevos/`).
//!
//! The achievement set for the game is the one players earn in Dolphin: its conditions read the
//! console's memory by the Wii's physical addresses (MEM1 from 0, MEM2 from `0x1000_0000`), the
//! layout the runtime keeps, so the game hands [`Client::new`] a reader over its memory and calls
//! [`Client::do_frame`] once a tick.
//!
//! Only Casual mode: RetroAchievements takes unlocks from native ports and recompilations in
//! Casual, not in Hardcore, so hardcore is turned off before anything is sent.
//!
//! The game is not identified by hashing the disc: rcheevos' Wii hash reads the disc's update
//! partition, which the extracted files (and WBFS images) do not have, and FaceShip runs one disc
//! only, which `sb4 recompile` has checked. So the hash RetroAchievements lists for that disc is
//! a constant, [`GAME_HASH`].

mod ffi;
mod net;

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use ffi::*;

/// The hash RetroAchievements lists for Super Mario Galaxy 2 (USA) (En,Fr,Es), the disc FaceShip
/// is made from: its game 190.
pub const GAME_HASH: &str = "c40d458e2064edb1298cf4f11e4648a5";

/// Reads `buf.len()` bytes of the console's memory at a physical address into `buf`, and returns
/// how many it read: 0 outside MEM1 and MEM2.
pub type ReadMemory = Box<dyn Fn(u32, &mut [u8]) -> u32 + Send + Sync>;

/// What happened, for the game to show and to log. Taken with [`Client::take_events`].
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    SignedIn {
        name: String,
    },
    SignInFailed(String),
    GameLoaded {
        title: String,
        unlocked: u32,
        total: u32,
        points_unlocked: u32,
        points_total: u32,
    },
    GameLoadFailed(String),
    Unlocked {
        title: String,
        description: String,
        points: u32,
    },
    Progress {
        title: String,
        progress: String,
    },
    Mastered,
    ServerError(String),
    /// An unlock could not be sent; rcheevos keeps it and sends it later.
    Disconnected,
    /// Every unlock that was waiting has been sent.
    Reconnected,
}

/// What rcheevos' callbacks reach through the client's user data.
struct Shared {
    read: ReadMemory,
    user_agent: String,
    events: Mutex<Vec<Event>>,
    /// Requests whose answer has not been handed to rcheevos yet: the client is not destroyed
    /// while there are any, since their callbacks point into it.
    in_flight: AtomicUsize,
}

impl Shared {
    fn push(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

/// One rcheevos client.
pub struct Client {
    raw: *mut rc_client_t,
    shared: *const Shared,
    /// rcheevos' frame, idle and reset calls are made one at a time.
    calls: Mutex<()>,
}

// rcheevos guards its own state with a mutex (it is built without `RC_NO_THREADS`); the calls
// that run the achievements are serialized by `calls`.
unsafe impl Send for Client {}
unsafe impl Sync for Client {}

impl Client {
    /// A client in Casual mode. `product` names the program for the server, as
    /// `FaceShip/1.0.1`: RetroAchievements asks every client to say who it is.
    pub fn new(product: &str, read: ReadMemory) -> Client {
        // SAFETY: the callbacks are the ones below; the client is checked for null.
        let raw = unsafe { rc_client_create(read_memory, server_call) };
        assert!(!raw.is_null(), "rcheevos: rc_client_create failed");
        let mut clause = [0 as c_char; 64];
        // SAFETY: rcheevos writes at most `clause.len()` bytes, terminated.
        unsafe { rc_client_get_user_agent_clause(raw, clause.as_mut_ptr(), clause.len()) };
        let user_agent = format!(
            "{product} ({}) {}",
            std::env::consts::OS,
            text(clause.as_ptr())
        );
        let shared = Box::into_raw(Box::new(Shared {
            read,
            user_agent,
            events: Mutex::new(Vec::new()),
            in_flight: AtomicUsize::new(0),
        }));
        // SAFETY: `raw` is a live client; `shared` lives until the client is destroyed.
        unsafe {
            rc_client_set_hardcore_enabled(raw, 0);
            rc_client_set_userdata(raw, shared.cast());
            rc_client_set_event_handler(raw, on_event);
            rc_client_enable_logging(raw, RC_CLIENT_LOG_LEVEL_INFO, on_log);
        }
        Client {
            raw,
            shared,
            calls: Mutex::new(()),
        }
    }

    /// Signs in with a token from [`sign_in_with_password`], then loads the game's achievements.
    /// How it went arrives as events.
    pub fn sign_in(&self, username: &str, token: &str) {
        let (Ok(username), Ok(token)) = (CString::new(username), CString::new(token)) else {
            self.shared().push(Event::SignInFailed(
                "the saved sign-in is not valid text".into(),
            ));
            return;
        };
        // SAFETY: rcheevos copies the strings before returning.
        unsafe {
            rc_client_begin_login_with_token(
                self.raw,
                username.as_ptr(),
                token.as_ptr(),
                on_token_login,
                std::ptr::null_mut(),
            )
        };
    }

    /// Once a game tick: checks every achievement against memory.
    pub fn do_frame(&self) {
        let _one = self.calls.lock().unwrap();
        // SAFETY: a live client.
        unsafe { rc_client_do_frame(self.raw) };
    }

    /// While the game is held (paused, or its window in the background): keeps the session
    /// alive and sends what waits, about once a second.
    pub fn idle(&self) {
        let _one = self.calls.lock().unwrap();
        // SAFETY: a live client.
        unsafe { rc_client_idle(self.raw) };
    }

    /// The game restarted: achievements that were part way are started again.
    pub fn reset(&self) {
        let _one = self.calls.lock().unwrap();
        // SAFETY: a live client.
        unsafe { rc_client_reset(self.raw) };
    }

    /// What the achievement set says the player is doing, made from the game's memory as of the
    /// last tick ("Mario is exploring Sky Station"): what RetroAchievements shows on the player's
    /// page. Empty before the game's set is loaded, or if it has none.
    pub fn rich_presence(&self) -> String {
        let _one = self.calls.lock().unwrap();
        let mut buffer = [0 as c_char; 256];
        // SAFETY: a live client; rcheevos writes at most `buffer.len()` bytes, terminated.
        unsafe { rc_client_get_rich_presence_message(self.raw, buffer.as_mut_ptr(), buffer.len()) };
        text(buffer.as_ptr())
    }

    /// What happened since the last call.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.shared().events.lock().unwrap())
    }

    fn shared(&self) -> &Shared {
        // SAFETY: `shared` lives as long as `self`.
        unsafe { &*self.shared }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // A request still out would call back into a destroyed client: then the client is left
        // to the end of the program instead.
        if self.shared().in_flight.load(Ordering::Acquire) != 0 {
            return;
        }
        // SAFETY: nothing else holds the client or `shared` any more.
        unsafe {
            rc_client_destroy(self.raw);
            drop(Box::from_raw(self.shared.cast_mut()));
        }
    }
}

/// A sign-in that lasts: the token takes the password's place, and is what the game signs in with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub token: String,
}

/// The file the sign-in is kept in, beside the settings (not in `settings.toml`, which the menu
/// rewrites and players copy around): the user name, then the token, a line each.
pub const CREDENTIALS_FILE: &str = "retroachievements";

impl Credentials {
    /// The sign-in kept in `dir`, if there is one.
    pub fn load(dir: &std::path::Path) -> Option<Credentials> {
        let text = std::fs::read_to_string(dir.join(CREDENTIALS_FILE)).ok()?;
        let mut lines = text.lines().map(str::trim);
        let (username, token) = (lines.next()?, lines.next()?);
        (!username.is_empty() && !token.is_empty()).then(|| Credentials { username: username.into(), token: token.into() })
    }

    /// Keeps the sign-in in `dir`, readable by its owner only where the system has such a thing.
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(dir)?;
        let path = dir.join(CREDENTIALS_FILE);
        let part = dir.join(format!("{CREDENTIALS_FILE}.part"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&part)?;
        writeln!(file, "{}\n{}", self.username, self.token)?;
        file.sync_all()?;
        std::fs::rename(part, path)
    }

    /// Signs out: forgets the sign-in kept in `dir`.
    pub fn forget(dir: &std::path::Path) -> std::io::Result<()> {
        match std::fs::remove_file(dir.join(CREDENTIALS_FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Signs in with a user name and password, for the launcher, and returns the token to keep in
/// place of the password (which is not kept). Waits for the server, up to a minute.
pub fn sign_in_with_password(
    product: &str,
    username: &str,
    password: &str,
) -> Result<Credentials, String> {
    let client = Client::new(product, Box::new(|_, _| 0));
    let (Ok(c_user), Ok(c_password)) = (CString::new(username), CString::new(password)) else {
        return Err("the user name and password cannot contain a zero byte".into());
    };
    let (sender, answer) = mpsc::channel::<Result<(), String>>();
    let sender = Box::into_raw(Box::new(sender));
    // SAFETY: rcheevos copies the strings; `on_password_login` takes back `sender`.
    unsafe {
        rc_client_begin_login_with_password(
            client.raw,
            c_user.as_ptr(),
            c_password.as_ptr(),
            on_password_login,
            sender.cast(),
        )
    };
    match answer.recv_timeout(Duration::from_secs(60)) {
        Ok(Ok(())) => {
            // SAFETY: signed in, so rcheevos has the user.
            let user = unsafe { rc_client_get_user_info(client.raw) };
            if user.is_null() {
                return Err("signed in, but no user came back".into());
            }
            // SAFETY: a live user record.
            let (name, token) = unsafe { (text((*user).username), text((*user).token)) };
            Ok(Credentials {
                username: name,
                token,
            })
        }
        Ok(Err(message)) => Err(message),
        Err(_) => {
            Err("RetroAchievements did not answer; check the connection and try again".into())
        }
    }
}

fn text(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: rcheevos' strings are terminated.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

/// # Safety
/// `client` is one made by [`Client::new`].
unsafe fn shared_of<'a>(client: *const rc_client_t) -> &'a Shared {
    unsafe { &*rc_client_get_userdata(client).cast::<Shared>() }
}

unsafe extern "C" fn read_memory(
    address: u32,
    buffer: *mut u8,
    num_bytes: u32,
    client: *mut rc_client_t,
) -> u32 {
    // SAFETY: rcheevos passes a buffer of `num_bytes` and its own client.
    unsafe {
        let buf = std::slice::from_raw_parts_mut(buffer, num_bytes as usize);
        (shared_of(client).read)(address, buf)
    }
}

/// `*mut c_void` that may cross to the request's thread: rcheevos' callback data, used once.
struct CallbackData(*mut c_void);
unsafe impl Send for CallbackData {}

unsafe extern "C" fn server_call(
    request: *const rc_api_request_t,
    callback: rc_client_server_callback_t,
    callback_data: *mut c_void,
    client: *mut rc_client_t,
) {
    // SAFETY: rcheevos' request and client, valid for this call: everything needed is copied.
    let (url, post, content_type, shared) = unsafe {
        (
            text((*request).url),
            (!(*request).post_data.is_null()).then(|| text((*request).post_data)),
            text((*request).content_type),
            shared_of(client),
        )
    };
    let user_agent = shared.user_agent.clone();
    let shared_addr = shared as *const Shared as usize;
    shared.in_flight.fetch_add(1, Ordering::AcqRel);
    let data = CallbackData(callback_data);
    std::thread::Builder::new()
        .name("cheevos-request".into())
        .spawn(move || {
            let data = data;
            let content_type = if content_type.is_empty() {
                "application/x-www-form-urlencoded"
            } else {
                &content_type
            };
            let answer = net::send(
                &url,
                post.as_deref().map(|body| (body, content_type)),
                &user_agent,
            );
            let response = rc_api_server_response_t {
                body: answer.body.as_ptr().cast(),
                body_length: answer.body.len(),
                http_status_code: answer.status,
            };
            // SAFETY: the callback rcheevos gave, once, with its data; `response` outlives the call.
            unsafe { callback(&response, data.0) };
            // SAFETY: the client, and so `Shared`, is not destroyed while this is above zero.
            unsafe { &*(shared_addr as *const Shared) }
                .in_flight
                .fetch_sub(1, Ordering::AcqRel);
        })
        .expect("cheevos: cannot start a thread");
}

unsafe extern "C" fn on_log(message: *const c_char, _client: *const rc_client_t) {
    eprintln!("[cheevos] {}", text(message));
}

unsafe extern "C" fn on_event(event: *const rc_client_event_t, client: *mut rc_client_t) {
    // SAFETY: rcheevos' event and client, valid for this call.
    let (event, shared) = unsafe { (&*event, shared_of(client)) };
    let achievement = || {
        // SAFETY: set for the achievement events.
        let a = unsafe { &*event.achievement };
        (
            text(a.title),
            text(a.description),
            a.points,
            text(a.measured_progress.as_ptr()),
        )
    };
    let pushed = match event.kind {
        RC_CLIENT_EVENT_ACHIEVEMENT_TRIGGERED => {
            let (title, description, points, _) = achievement();
            Event::Unlocked {
                title,
                description,
                points,
            }
        }
        RC_CLIENT_EVENT_ACHIEVEMENT_PROGRESS_INDICATOR_SHOW
        | RC_CLIENT_EVENT_ACHIEVEMENT_PROGRESS_INDICATOR_UPDATE => {
            let (title, _, _, progress) = achievement();
            Event::Progress { title, progress }
        }
        RC_CLIENT_EVENT_GAME_COMPLETED => Event::Mastered,
        // SAFETY: set for the server error event.
        RC_CLIENT_EVENT_SERVER_ERROR => {
            Event::ServerError(unsafe { text((*event.server_error).error_message) })
        }
        RC_CLIENT_EVENT_DISCONNECTED => Event::Disconnected,
        RC_CLIENT_EVENT_RECONNECTED => Event::Reconnected,
        // Leaderboards are not submitted in Casual mode, and the rest needs nothing shown.
        _ => return,
    };
    shared.push(pushed);
}

fn failure(result: c_int, message: *const c_char) -> String {
    let message = text(message);
    if message.is_empty() {
        format!("error {result}")
    } else {
        message
    }
}

unsafe extern "C" fn on_token_login(
    result: c_int,
    message: *const c_char,
    client: *mut rc_client_t,
    _: *mut c_void,
) {
    // SAFETY: rcheevos' own client.
    let shared = unsafe { shared_of(client) };
    if result != RC_OK {
        shared.push(Event::SignInFailed(failure(result, message)));
        return;
    }
    // SAFETY: signed in, so the user is there.
    let user = unsafe { rc_client_get_user_info(client) };
    let name = if user.is_null() {
        String::new()
    } else {
        unsafe { text((*user).display_name) }
    };
    shared.push(Event::SignedIn { name });
    let hash = CString::new(GAME_HASH).unwrap();
    // SAFETY: rcheevos copies the hash.
    unsafe {
        rc_client_begin_load_game(client, hash.as_ptr(), on_game_loaded, std::ptr::null_mut())
    };
}

unsafe extern "C" fn on_game_loaded(
    result: c_int,
    message: *const c_char,
    client: *mut rc_client_t,
    _: *mut c_void,
) {
    // SAFETY: rcheevos' own client.
    let shared = unsafe { shared_of(client) };
    if result != RC_OK {
        shared.push(Event::GameLoadFailed(failure(result, message)));
        return;
    }
    // SAFETY: a game is loaded; the summary is ours to fill.
    let (title, summary) = unsafe {
        let game = rc_client_get_game_info(client);
        let mut summary: rc_client_user_game_summary_t = std::mem::zeroed();
        rc_client_get_user_game_summary(client, &mut summary);
        (
            if game.is_null() {
                String::new()
            } else {
                text((*game).title)
            },
            summary,
        )
    };
    shared.push(Event::GameLoaded {
        title,
        unlocked: summary.num_unlocked_achievements,
        total: summary.num_core_achievements,
        points_unlocked: summary.points_unlocked,
        points_total: summary.points_core,
    });
}

unsafe extern "C" fn on_password_login(
    result: c_int,
    message: *const c_char,
    _: *mut rc_client_t,
    userdata: *mut c_void,
) {
    // SAFETY: `sign_in_with_password` gave this sender, for this one call.
    let sender = unsafe { Box::from_raw(userdata.cast::<mpsc::Sender<Result<(), String>>>()) };
    let _ = sender.send(if result == RC_OK {
        Ok(())
    } else {
        Err(failure(result, message))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_names_the_program_and_rcheevos() {
        let client = Client::new("FaceShip/1.0.1", Box::new(|_, _| 0));
        let agent = &client.shared().user_agent;
        assert!(agent.starts_with("FaceShip/1.0.1 ("), "{agent}");
        assert!(agent.contains("rcheevos/"), "{agent}");
    }

    #[test]
    fn memory_reads_go_through_the_reader() {
        let client = Client::new(
            "FaceShip/test",
            Box::new(|addr, buf| {
                buf.iter_mut()
                    .enumerate()
                    .for_each(|(i, b)| *b = (addr as usize + i) as u8);
                buf.len() as u32
            }),
        );
        let mut buf = [0u8; 4];
        // SAFETY: the client's own callback, as rcheevos calls it.
        let n = unsafe { read_memory(0x10, buf.as_mut_ptr(), 4, client.raw) };
        assert_eq!((n, buf), (4, [0x10, 0x11, 0x12, 0x13]));
    }

    #[test]
    fn credentials_are_kept_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("sb4-cheevos-test-{}", std::process::id()));
        let kept = Credentials { username: "Mario".into(), token: "abc123".into() };
        kept.save(&dir).unwrap();
        assert_eq!(Credentials::load(&dir), Some(kept));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(CREDENTIALS_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "readable by others: {mode:o}");
        }
        Credentials::forget(&dir).unwrap();
        assert_eq!(Credentials::load(&dir), None);
        Credentials::forget(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_is_lower_case_md5() {
        assert_eq!(GAME_HASH.len(), 32);
        assert!(
            GAME_HASH
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
    }
}
