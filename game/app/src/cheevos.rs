//! RetroAchievements, in Casual mode (see `sb4_cheevos`): on when the launcher has kept a
//! sign-in, off otherwise. The achievements are checked once a tick of the game's main loop
//! (`hle_frame_loop`); what happens is shown as notices over the game and written to the log.

use std::sync::OnceLock;
use std::time::Duration;

use sb4_cheevos::{Client, Credentials, Event};
use sb4_runtime::Mem;

static CLIENT: OnceLock<Client> = OnceLock::new();

/// How often events are shown, and the session kept alive while the game is held.
const POLL: Duration = Duration::from_millis(250);
const IDLE_EVERY: u32 = 4;

/// Signs in with the sign-in the launcher kept, if any, and starts the thread that shows what
/// happens. The achievements read `mem` by physical address, as rcheevos' Wii map has it.
pub fn start(mem: Mem) {
    let dir = sb4_settings::Settings::default_dir();
    let Some(credentials) = Credentials::load(&dir) else { return };
    let product = format!("FaceShip/{}", env!("CARGO_PKG_VERSION"));
    let client = Client::new(
        &product,
        Box::new(move |address, buf| match mem.bytes(address, buf.len() as u32) {
            Some(bytes) => {
                buf.copy_from_slice(bytes);
                buf.len() as u32
            }
            // Between MEM1 and MEM2, or past MEM2: nothing there.
            None => 0,
        }),
    );
    client.sign_in(&credentials.username, &credentials.token);
    if CLIENT.set(client).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("cheevos".into()).spawn(|| {
        let client = CLIENT.get().expect("set above");
        for n in 1u32.. {
            std::thread::sleep(POLL);
            // Held, the game's loop does not run: rcheevos is kept going from here instead.
            if n % IDLE_EVERY == 0 && sb4_runtime::clock::is_held() {
                client.idle();
            }
            for event in client.take_events() {
                show(event);
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("[cheevos] could not start its thread: {e}");
    }
}

/// Once a tick of the game's main loop, after the game's own.
pub fn tick() {
    if let Some(client) = CLIENT.get() {
        client.do_frame();
    }
}

fn show(event: Event) {
    let (heading, body) = match event {
        Event::SignedIn { name } => {
            eprintln!("[cheevos] signed in as {name}");
            return;
        }
        Event::SignInFailed(why) => ("RetroAchievements".to_string(), format!("Couldn't sign in: {why}")),
        Event::GameLoaded { title, unlocked, total, points_unlocked, points_total } => {
            eprintln!("[cheevos] {title}: {unlocked} of {total} achievements, {points_unlocked} of {points_total} points (Casual)");
            ("RetroAchievements".to_string(), format!("{unlocked} of {total} achievements unlocked (Casual)"))
        }
        Event::GameLoadFailed(why) => ("RetroAchievements".to_string(), format!("Couldn't load the achievements: {why}")),
        Event::Unlocked { title, description, points } => {
            eprintln!("[cheevos] unlocked: {title} ({points} points): {description}");
            ("Achievement unlocked".to_string(), format!("{title} ({points} points)"))
        }
        Event::Progress { title, progress } => {
            eprintln!("[cheevos] {title}: {progress}");
            return;
        }
        Event::Mastered => ("Mastered!".to_string(), "Every achievement of the game is yours".to_string()),
        Event::ServerError(why) => ("RetroAchievements".to_string(), format!("The server said: {why}")),
        Event::Disconnected => ("RetroAchievements".to_string(), "Offline: unlocks are sent when the connection is back".to_string()),
        Event::Reconnected => ("RetroAchievements".to_string(), "Back online: every unlock is sent".to_string()),
    };
    eprintln!("[cheevos] {heading}: {body}");
    sb4_render::notice::show(heading, body);
}
