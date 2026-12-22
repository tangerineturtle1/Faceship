//! Nintendo Switch controllers over Bluetooth, connected by the game itself (Windows), and the
//! player's dominant hand.
//!
//! - **Switch 1** (Joy-Con, Pro Controller: classic Bluetooth). Windows' own driver reads them
//!   and SDL plays them (`sdl.rs`) once Windows has them paired; what is added here is the
//!   pairing, with no visit to Windows' Bluetooth settings: one whose Sync button is pressed is
//!   paired ([`pair_win`], from OpenSmash-Ultimate's `hle_padbt.c`). From then on, as on the
//!   console, any of its buttons connects it: it wakes toward the last host it was paired with.
//! - **Switch 2** (Joy-Con 2, Pro Controller 2: Bluetooth LE, which SDL does not drive over
//!   Bluetooth). Found by their advertisements, connected and read here ([`ble_win`] the
//!   transport, [`hub`] the controllers and pads, [`proto`] the protocol, from mkw-recomp). One in
//!   Sync is bonded to this PC, so that its buttons wake it toward the PC afterwards.
//!
//! Two Joy-Cons play as one controller, held as the Wii Remote and Nunchuk were: the Joy-Con in
//! the player's dominant hand is the remote, and its turning points (for Switch 1 Joy-Cons, SDL's
//! joined pad has both Joy-Cons' sensors, and `sdl.rs` reads the dominant hand's). A Joy-Con
//! alone is held sideways.
//!
//! Each is an option of the Controls page (`joycon_pairing`, `joycon2`, `dominant_hand`), read
//! here as the input host is configured; off by default, as they use the Bluetooth radio.

#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod ble_win;
pub(crate) mod hub;
#[cfg(windows)]
mod pair_win;
pub(crate) mod proto;

use crate::Connected;
use sb4_settings::{DominantHand, InputSettings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The options, as the input host was last configured.
static PAIR_SWITCH1: AtomicBool = AtomicBool::new(false);
static CONNECT_SWITCH2: AtomicBool = AtomicBool::new(false);
static LEFT_HANDED: AtomicBool = AtomicBool::new(false);
/// Switch 1 controllers may be looked for now: the settings menu is open, or no controller is
/// connected. (Looking for them takes much of the radio's time for a few seconds at a go, and
/// a Bluetooth controller or headset already connected could stutter meanwhile: not while the
/// game is played on one.)
static MAY_INQUIRE: AtomicBool = AtomicBool::new(true);

/// The Switch 2 controllers' pads, shared with the transport's thread once it runs.
fn shared() -> &'static Arc<Mutex<hub::Shared>> {
    static SHARED: OnceLock<Arc<Mutex<hub::Shared>>> = OnceLock::new();
    SHARED.get_or_init(|| Arc::new(Mutex::new(hub::Shared::new())))
}

fn lock() -> std::sync::MutexGuard<'static, hub::Shared> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the options of `settings`; starts what they turn on (each starts once, and stops
/// looking while its option is off).
pub(crate) fn configure(settings: &InputSettings) {
    PAIR_SWITCH1.store(settings.joycon_pairing, Ordering::Relaxed);
    CONNECT_SWITCH2.store(settings.joycon2, Ordering::Relaxed);
    LEFT_HANDED.store(settings.dominant_hand == DominantHand::Left, Ordering::Relaxed);
    #[cfg(all(windows, not(test)))]
    {
        if settings.joycon_pairing {
            pair_win::start();
        }
        if settings.joycon2 {
            ble_win::start(shared().clone());
        }
    }
}

/// The player holds the Wii Remote in the left hand.
pub(crate) fn left_handed() -> bool {
    LEFT_HANDED.load(Ordering::Relaxed)
}

pub(crate) fn pair_switch1() -> bool {
    PAIR_SWITCH1.load(Ordering::Relaxed)
}

pub(crate) fn connect_switch2() -> bool {
    CONNECT_SWITCH2.load(Ordering::Relaxed)
}

/// Whether Switch 1 controllers may be looked for now (see [`MAY_INQUIRE`]).
pub(crate) fn set_may_inquire(may: bool) {
    MAY_INQUIRE.store(may, Ordering::Relaxed);
}

pub(crate) fn may_inquire() -> bool {
    MAY_INQUIRE.load(Ordering::Relaxed)
}

/// Adds the Switch 2 controllers' pads to `out`: with their motion since the last such read when
/// `take` (the game's own read), else as they are.
pub(crate) fn read(out: &mut Vec<Connected>, take: bool) {
    if !connect_switch2() {
        return;
    }
    let mut shared = lock();
    if take { shared.read(out) } else { shared.peek(out) }
}

pub(crate) fn forget_motion() {
    lock().forget_motion();
}

/// Runs the motors at `level`, but for the pad `second` names, at the level given with it.
pub(crate) fn rumble(level: f32, second: Option<(&str, f32)>) {
    lock().rumble(level, second);
}

/// A Switch 2 controller is connected.
pub(crate) fn any() -> bool {
    connect_switch2() && lock().any()
}
