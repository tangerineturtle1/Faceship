//! Switch 2 controllers over Bluetooth LE, above the transport: each connected controller's
//! session (its handshake, replies and reports), the pads they make (a Pro Controller 2, two
//! Joy-Con 2 as one controller, or one Joy-Con 2 held sideways), and what the input host reads of
//! them. The transport (`ble_win.rs`) finds and connects the controllers and hands each link
//! here; everything here runs on the transport's thread, but for what the input host reads.
//!
//! The flow follows mkw-recomp's `switch2.c` (from seedds/mkw-neo's session): identity,
//! pairing when the controller is in Sync, stick calibration, gyro offset, features, then
//! reports. The player lights are written once a second: the link drops after about ten
//! seconds without a write from the host.

use super::proto::{self, Rest, StickCal, Use, button as b};
use crate::{Connected, Motion, Pad};
use sb4_settings::{PadAxis, PadButton, PadKind};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One connected controller, as the transport holds it. Dropping it disconnects it.
pub(crate) trait Link {
    /// To the command characteristic, without response.
    fn write_cmd(&self, d: &[u8]) -> bool;
    /// To its vibration characteristic, if it has one.
    fn write_vib(&self, d: &[u8]) -> bool;
    /// Turns its input reports on.
    fn start_input(&self) -> bool;
}

/// What the transport hears, from its own threads.
#[derive(Debug)]
pub(crate) enum Event {
    /// An advertisement's manufacturer data.
    Advert { addr: u64, company: u16, data: Vec<u8> },
    /// A command's reply from the link `link`.
    Reply { link: u32, data: Vec<u8> },
    Report { link: u32, data: Vec<u8> },
    Gone { link: u32 },
}

/// How long a command waits for its reply.
const REPLY_WAIT: Duration = Duration::from_secs(2);
/// How often the player lights are written, which keeps the link alive.
const LIGHTS: Duration = Duration::from_secs(1);
/// A controller whose connection failed is not tried again for this long.
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// The input host has not read the pads for this long: nothing gathers and the motors stop.
const STALE: Duration = Duration::from_millis(500);

/// The controllers' options, as the input host last set them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Options {
    /// Of two Joy-Cons, the left one points (else the right).
    pub left_handed: bool,
}

struct Session<L> {
    id: u32,
    addr: u64,
    link: L,
    pid: u16,
    /// Why it was connected: in Sync it is bonded to this PC.
    use_: Use,
    /// Its pad's number (which is also its player lights').
    pad: usize,
    serial: String,
    cal: [StickCal; 2],
    rest: Rest,
    factory: Option<[f32; 3]>,
    report: Option<proto::Report>,
    /// The command a reply is awaited for, and the reply once it came.
    want: u8,
    reply: Option<Vec<u8>>,
    /// Silent rumble packets still to send after the motors stopped (a write can be lost).
    quiet: u8,
    seq: u8,
    next_lights: Instant,
}

/// What the input host reads of one pad.
#[derive(Clone, Debug)]
struct Gathered {
    pad: usize,
    name: String,
    state: Pad,
    turned: [f32; 3],
    turns: u32,
    last_turning: Option<[f32; 3]>,
    jolt: Option<[f32; 3]>,
    push: Option<[f32; 3]>,
}

impl Gathered {
    fn forget(&mut self) {
        (self.turned, self.turns, self.last_turning, self.jolt) = ([0.0; 3], 0, None, None);
    }

    fn take(&mut self) -> Connected {
        let turning = (self.turns > 0).then(|| self.turned.map(|v| v / self.turns as f32)).or(self.last_turning);
        self.last_turning = turning;
        (self.turned, self.turns) = ([0.0; 3], 0);
        let accel = self.jolt.take().or(self.push);
        Connected { pad: self.state, kind: PadKind::Switch, name: self.name.clone(), motion: Some(Motion { gyro: turning, accel, touch: None, trackball: false }) }
    }

    fn peek(&self) -> Connected {
        Connected { pad: self.state, kind: PadKind::Switch, name: self.name.clone(), motion: None }
    }
}

fn off_weight(p: [f32; 3]) -> f32 {
    ((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - 1.0).abs()
}

/// What the transport's thread and the input host share.
pub(crate) struct Shared {
    pads: Vec<Gathered>,
    /// How hard the motors run (0 to 1), and the one pad that runs at a level of its own.
    level: f32,
    second: Option<(String, f32)>,
    taken: Instant,
}

impl Shared {
    pub fn new() -> Shared {
        Shared { pads: Vec::new(), level: 0.0, second: None, taken: Instant::now() }
    }

    /// Adds every pad to `out`, with its motion since the last such read.
    pub fn read(&mut self, out: &mut Vec<Connected>) {
        self.taken = Instant::now();
        out.extend(self.pads.iter_mut().map(Gathered::take));
    }

    /// Adds every pad to `out` as it is, leaving its motion for the game's next read.
    pub fn peek(&self, out: &mut Vec<Connected>) {
        out.extend(self.pads.iter().map(Gathered::peek));
    }

    pub fn forget_motion(&mut self) {
        self.pads.iter_mut().for_each(Gathered::forget);
    }

    pub fn rumble(&mut self, level: f32, second: Option<(&str, f32)>) {
        self.level = level.clamp(0.0, 1.0);
        self.second = second.map(|(name, level)| (name.to_string(), level.clamp(0.0, 1.0)));
    }

    pub fn any(&self) -> bool {
        !self.pads.is_empty()
    }
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn kind_name(pid: u16) -> &'static str {
    match pid {
        proto::PID_PRO => "Pro Controller 2",
        proto::PID_JOYCON_L => "Joy-Con 2 (L)",
        _ => "Joy-Con 2 (R)",
    }
}

fn log(text: std::fmt::Arguments) {
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[input] {text}\n"));
}

/// The controllers and their pads, on the transport's thread.
pub(crate) struct Hub<L> {
    events: Receiver<Event>,
    sessions: Vec<Session<L>>,
    /// The link whose handshake runs, and whether it went meanwhile.
    busy: Option<(u32, bool)>,
    /// Controllers whose advertisements asked to be connected, and those whose connection
    /// failed lately.
    pending: Vec<(u64, u16, Use)>,
    failed: Vec<(u64, Instant)>,
    /// This PC's Bluetooth address, little endian: what a paired controller wakes toward.
    host: [u8; 6],
    shared: Arc<Mutex<Shared>>,
    random: u64,
    pub options: Options,
}

impl<L: Link> Hub<L> {
    pub fn new(events: Receiver<Event>, host: [u8; 6], shared: Arc<Mutex<Shared>>) -> Hub<L> {
        let random = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9, |d| d.as_nanos() as u64) | 1;
        Hub { events, sessions: Vec::new(), busy: None, pending: Vec::new(), failed: Vec::new(), host, shared, random, options: Options::default() }
    }

    /// The next controller an advertisement asked to be connected: its address, product id and
    /// what to do.
    pub fn next_pending(&mut self) -> Option<(u64, u16, Use)> {
        (!self.pending.is_empty()).then(|| self.pending.remove(0))
    }

    /// Its connection failed: not tried again for a while.
    pub fn give_up(&mut self, addr: u64, why: &str) {
        log(format_args!("Switch 2 controller {addr:012X}: {why}"));
        self.failed.retain(|(_, at)| at.elapsed() < RETRY_AFTER);
        self.failed.push((addr, Instant::now()));
    }

    /// Lets go of every controller (they disconnect), as when the option is turned off.
    pub fn clear(&mut self) {
        self.sessions.clear();
        self.pending.clear();
        lock(&self.shared).pads.clear();
    }

    /// Takes what the transport heard, waiting up to `ms` for the first of it.
    pub fn pump(&mut self, ms: u64) {
        let first = match self.events.recv_timeout(Duration::from_millis(ms)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        };
        self.handle(first);
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Advert { addr, company, data } => {
                let Some(advert) = (company == proto::COMPANY_ID).then(|| proto::parse_advert(&data)).flatten() else { return };
                let use_ = proto::advert_use(&advert, &self.host);
                let known = self.sessions.iter().any(|s| s.addr == addr) || self.pending.iter().any(|p| p.0 == addr);
                let failed = self.failed.iter().any(|&(a, at)| a == addr && at.elapsed() < RETRY_AFTER);
                if use_ != Use::Ignore && !known && !failed && self.pending.len() < 8 {
                    self.pending.push((addr, advert.pid, use_));
                }
            }
            Event::Reply { link, data } => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == link)
                    && s.want != 0
                    && proto::reply_is(&data, s.want)
                {
                    s.reply = Some(data);
                }
            }
            Event::Report { link, data } => self.report(link, &data),
            Event::Gone { link } => {
                if let Some((busy, gone)) = &mut self.busy
                    && *busy == link
                {
                    *gone = true;
                } else {
                    self.drop_session(link);
                }
            }
        }
    }

    fn drop_session(&mut self, link: u32) {
        let Some(i) = self.sessions.iter().position(|s| s.id == link) else { return };
        let s = self.sessions.remove(i);
        log(format_args!("{} disconnected", kind_name(s.pid)));
        self.publish(s.pad, None);
    }

    /// Sends a command and waits for its reply (the controller has one reply channel).
    fn command(&mut self, link: u32, cmd: u8, sub: u8, payload: &[u8]) -> Option<Vec<u8>> {
        let s = self.sessions.iter_mut().find(|s| s.id == link)?;
        (s.want, s.reply) = (cmd, None);
        if !s.link.write_cmd(&proto::command(cmd, sub, payload)) {
            s.want = 0;
            return None;
        }
        let until = Instant::now() + REPLY_WAIT;
        loop {
            let s = self.sessions.iter_mut().find(|s| s.id == link)?;
            if let Some(reply) = s.reply.take() {
                s.want = 0;
                return Some(reply);
            }
            if Instant::now() >= until || self.busy.is_some_and(|(id, gone)| id == link && gone) {
                s.want = 0;
                log(format_args!("{}: command {cmd:#04x} had no answer", kind_name(s.pid)));
                return None;
            }
            self.pump(10);
        }
    }

    fn read_memory(&mut self, link: u32, len: u8, addr: u32) -> Option<Vec<u8>> {
        let reply = self.command(link, proto::CMD_MEMORY, proto::SUB_MEMORY_READ, &proto::memory_payload(len, addr))?;
        (reply.len() >= proto::REPLY_DATA + usize::from(len) && reply[8] == len).then(|| reply[proto::REPLY_DATA..proto::REPLY_DATA + usize::from(len)].to_vec())
    }

    fn read_stick_cal(&mut self, link: u32, slot: usize) -> StickCal {
        let (user, factory) = if slot == 0 { (proto::ADDR_USER_STICK1, proto::ADDR_FACTORY_STICK1) } else { (proto::ADDR_USER_STICK2, proto::ADDR_FACTORY_STICK2) };
        [user, factory].into_iter().find_map(|addr| self.read_memory(link, 0x0B, addr).and_then(|d| proto::parse_stick_cal(&d))).unwrap_or_default()
    }

    fn random_key(&mut self) -> [u8; 16] {
        let mut key = [0u8; 16];
        for k in &mut key {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            *k = self.random as u8;
        }
        key
    }

    /// The console's pairing: from then on a press of any button wakes the controller toward
    /// this PC. A step that fails leaves it playing, but needing Sync again next time.
    fn bond(&mut self, link: u32, pid: u16) {
        let host = proto::pair_host_payload(&self.host);
        let mut ok = self.command(link, proto::CMD_PAIR, proto::SUB_PAIR_HOST, &host).is_some();
        for sub in [proto::SUB_PAIR_KEY1, proto::SUB_PAIR_KEY2] {
            let key = proto::pair_key_payload(&self.random_key());
            ok = ok && self.command(link, proto::CMD_PAIR, sub, &key).is_some();
        }
        ok = ok && self.command(link, proto::CMD_PAIR, proto::SUB_PAIR_DONE, &[0]).is_some();
        if ok {
            log(format_args!("{} paired with this PC: from now on any of its buttons connects it", kind_name(pid)));
        } else {
            log(format_args!("{} not paired (no answer): it plays now, but needs Sync again next time", kind_name(pid)));
        }
    }

    /// A controller connected, its characteristics found and its replies coming: its handshake,
    /// then its pad. False when the handshake failed (the link is dropped, which disconnects it).
    pub fn add(&mut self, id: u32, addr: u64, link: L, pid: u16, use_: Use) -> bool {
        self.sessions.push(Session {
            id,
            addr,
            link,
            pid,
            use_,
            pad: usize::MAX,
            serial: String::new(),
            cal: [StickCal::default(); 2],
            rest: Rest::default(),
            factory: None,
            report: None,
            want: 0,
            reply: None,
            quiet: 0,
            seq: 0,
            next_lights: Instant::now(),
        });
        self.busy = Some((id, false));
        let ok = self.handshake(id, addr);
        let gone = self.busy.take().is_some_and(|(_, gone)| gone);
        if ok && !gone {
            return true;
        }
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            let s = self.sessions.remove(i);
            if s.pad != usize::MAX {
                self.publish(s.pad, None);
            }
        }
        self.give_up(addr, if ok { "it disconnected while connecting" } else { "the handshake failed" });
        false
    }

    fn handshake(&mut self, id: u32, addr: u64) -> bool {
        let Some((vid, pid, serial)) = self.read_memory(id, 0x40, proto::ADDR_INFO).and_then(|d| proto::parse_info(&d)) else {
            log(format_args!("Switch 2 controller {addr:012X}: it did not answer the identity read"));
            return false;
        };
        if vid != proto::VENDOR_ID {
            return false;
        }
        let pairing = self.sessions.iter().any(|s| s.id == id && s.use_ == Use::Pair);
        if pairing {
            self.bond(id, pid);
        }
        let factory = self.read_memory(id, 16, proto::ADDR_GYRO_CAL).and_then(|d| proto::parse_gyro_cal(&d, pid));
        let cal0 = self.read_stick_cal(id, 0);
        let cal1 = if pid == proto::PID_PRO { self.read_stick_cal(id, 1) } else { StickCal::default() };
        let features = [proto::FEATURES, 0, 0, 0];
        self.command(id, proto::CMD_FEATURE, proto::SUB_FEATURE_SET, &features);
        if self.command(id, proto::CMD_FEATURE, proto::SUB_FEATURE_ENABLE, &features).is_none() {
            log(format_args!("{}: turning its reports on was refused", kind_name(pid)));
            return false;
        }
        let pad = self.pad_for(pid);
        let joined = self.sessions.iter().any(|s| s.pad == pad);
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) else { return false };
        (s.pid, s.serial, s.factory, s.cal, s.pad) = (pid, serial, factory, [cal0, cal1], pad);
        s.next_lights = Instant::now();
        if !s.link.start_input() {
            log(format_args!("{}: its reports could not be turned on", kind_name(pid)));
            return false;
        }
        log(format_args!(
            "{} {} connected over Bluetooth{}",
            kind_name(pid),
            s.serial,
            if joined { ", with its other Joy-Con: one controller" } else if pid != proto::PID_PRO { ", alone: held sideways" } else { "" }
        ));
        self.lights(id);
        true
    }

    /// A Joy-Con joins the pad that holds the other side's one alone; anything else starts a
    /// pad, numbered as the first free one.
    fn pad_for(&self, pid: u16) -> usize {
        if pid != proto::PID_PRO {
            let other = if pid == proto::PID_JOYCON_L { proto::PID_JOYCON_R } else { proto::PID_JOYCON_L };
            let mut lone = self.sessions.iter().filter(|s| s.pad != usize::MAX).filter(|s| {
                let mates: Vec<u16> = self.sessions.iter().filter(|t| t.pad == s.pad).map(|t| t.pid).collect();
                mates == [other]
            });
            if let Some(s) = lone.next() {
                return s.pad;
            }
        }
        (0..).find(|n| !self.sessions.iter().any(|s| s.pad == *n)).unwrap_or(0)
    }

    fn lights(&mut self, id: u32) {
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) else { return };
        let pattern = proto::LED_PATTERN[s.pad % 8];
        s.link.write_cmd(&proto::command(proto::CMD_LEDS, proto::SUB_LEDS_SET, &[pattern, 0, 0, 0]));
        s.next_lights = Instant::now() + LIGHTS;
    }

    fn report(&mut self, link: u32, data: &[u8]) {
        let Some(r) = proto::parse_report(data) else { return };
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == link) else { return };
        if s.pad == usize::MAX {
            return;
        }
        s.report = Some(r);
        s.rest.update(&r.raw);
        let pad = s.pad;
        self.publish(pad, Some(link));
    }

    /// The pad numbered `pad` as its controllers make it now, for the input host: its buttons
    /// and sticks, and, when `from` is the controller that points, its motion.
    fn publish(&mut self, pad: usize, from: Option<u32>) {
        let members: Vec<&Session<L>> = self.sessions.iter().filter(|s| s.pad == pad && s.report.is_some()).collect();
        let mut shared = lock(&self.shared);
        let reading = shared.taken.elapsed() < STALE;
        if members.is_empty() {
            shared.pads.retain(|g| g.pad != pad);
            return;
        }
        let Some((state, name, pointer, map)) = assemble(&members, self.options) else { return };
        let index = match shared.pads.iter().position(|g| g.pad == pad) {
            Some(i) => i,
            None => {
                shared.pads.push(Gathered { pad, name: String::new(), state: Pad::default(), turned: [0.0; 3], turns: 0, last_turning: None, jolt: None, push: None });
                shared.pads.len() - 1
            }
        };
        let g = &mut shared.pads[index];
        if g.name != name {
            // A pad that changed shape (a Joy-Con joined or left) is a new controller to the game.
            g.forget();
            g.name = name.to_string();
        }
        g.state = state;
        if !reading {
            g.forget();
        }
        let Some(pointer) = members.iter().find(|s| s.id == pointer) else { return };
        if from != Some(pointer.id) {
            return;
        }
        let r = pointer.report.expect("members have reports");
        let (gyro, accel) = proto::motion(&r.raw, map, pointer.rest.bias.or(pointer.factory));
        g.turned = [0, 1, 2].map(|i| g.turned[i] + gyro[i]);
        g.turns += 1;
        g.push = Some(accel);
        if g.jolt.is_none_or(|j| off_weight(accel) > off_weight(j)) {
            g.jolt = Some(accel);
        }
    }

    /// Every ~15 ms: the motors, and the player lights once a second.
    pub fn tick(&mut self) {
        let (level, second, reading) = {
            let shared = lock(&self.shared);
            (shared.level, shared.second.clone(), shared.taken.elapsed() < STALE)
        };
        let names: Vec<(usize, String)> = lock(&self.shared).pads.iter().map(|g| (g.pad, g.name.clone())).collect();
        let now = Instant::now();
        let mut due = Vec::new();
        for s in &mut self.sessions {
            if s.pad == usize::MAX {
                continue;
            }
            let name = names.iter().find(|(p, _)| *p == s.pad).map(|(_, n)| n.as_str());
            let level = match (&second, name) {
                (Some((second, l)), Some(name)) if second == name => *l,
                _ => level,
            };
            let level = if reading { level } else { 0.0 };
            // As on an Xbox pad: the Wii Remote's motor is a firm buzz, mostly high.
            let v = proto::Haptic::from_levels(0.1875 * level, 0.75 * level);
            let send = if v.on() {
                s.quiet = 3;
                true
            } else if s.quiet > 0 {
                s.quiet -= 1;
                true
            } else {
                false
            };
            if send {
                s.link.write_vib(&proto::rumble_packet(&v, s.seq));
                s.seq = s.seq.wrapping_add(1);
            }
            if now >= s.next_lights {
                due.push(s.id);
            }
        }
        for id in due {
            self.lights(id);
        }
    }
}

/// A pad from its controllers: its state, its name, the controller that points and how that
/// one is held. `None` when they make no pad.
fn assemble<L>(members: &[&Session<L>], options: Options) -> Option<(Pad, &'static str, u32, &'static [i8; 6])> {
    let by = |pid: u16| members.iter().find(|s| s.pid == pid).copied();
    let (pro, left, right) = (by(proto::PID_PRO), by(proto::PID_JOYCON_L), by(proto::PID_JOYCON_R));
    let mut pad = Pad::default();
    match (pro, left, right) {
        (Some(p), _, _) => {
            let r = p.report?;
            upright(&mut pad, r.buttons);
            set_stick(&mut pad, true, proto::stick(&p.cal[0], r.lx, r.ly));
            set_stick(&mut pad, false, proto::stick(&p.cal[1], r.rx, r.ry));
            Some((pad, "Pro Controller 2", p.id, &proto::MAP_PRO))
        }
        (None, Some(l), Some(r)) => {
            let (lr, rr) = (l.report?, r.report?);
            upright(&mut pad, lr.buttons | rr.buttons);
            set_stick(&mut pad, true, proto::stick(&l.cal[0], lr.lx, lr.ly));
            set_stick(&mut pad, false, proto::stick(&r.cal[0], rr.rx, rr.ry));
            let pointer = if options.left_handed { l.id } else { r.id };
            Some((pad, "Joy-Con 2 (L+R)", pointer, &proto::MAP_UPRIGHT))
        }
        (None, Some(l), None) => {
            sideways(&mut pad, l, false);
            Some((pad, "Joy-Con 2 (L)", l.id, &proto::MAP_LEFT_SIDEWAYS))
        }
        (None, None, Some(r)) => {
            sideways(&mut pad, r, true);
            Some((pad, "Joy-Con 2 (R)", r.id, &proto::MAP_RIGHT_SIDEWAYS))
        }
        (None, None, None) => None,
    }
}

fn set_stick(pad: &mut Pad, left: bool, v: [f32; 2]) {
    let (x, y) = if left { (PadAxis::LeftStickX, PadAxis::LeftStickY) } else { (PadAxis::RightStickX, PadAxis::RightStickY) };
    pad.set_axis(x, v[0]);
    pad.set_axis(y, v[1]);
}

/// A Pro Controller 2's buttons, or a pair of Joy-Cons' (as one controller): where a Switch Pro
/// Controller has them, A on the right.
fn upright(pad: &mut Pad, bits: u32) {
    let held = |bit: u32| bits & bit != 0;
    for (to, bit) in [
        (PadButton::East, b::A),
        (PadButton::South, b::B),
        (PadButton::North, b::X),
        (PadButton::West, b::Y),
        (PadButton::LeftTrigger, b::L),
        (PadButton::RightTrigger, b::R),
        (PadButton::Start, b::PLUS),
        (PadButton::Select, b::MINUS),
        (PadButton::Mode, b::HOME),
        (PadButton::LeftThumb, b::LSTICK),
        (PadButton::RightThumb, b::RSTICK),
        (PadButton::DPadUp, b::UP),
        (PadButton::DPadDown, b::DOWN),
        (PadButton::DPadLeft, b::LEFT),
        (PadButton::DPadRight, b::RIGHT),
    ] {
        pad.set_button(to, held(bit));
    }
    pad.set_axis(PadAxis::LeftZ, if held(b::ZL) { 1.0 } else { 0.0 });
    pad.set_axis(PadAxis::RightZ, if held(b::ZR) { 1.0 } else { 0.0 });
}

/// A Joy-Con alone, held sideways with its stick on the player's left: the left one turned a
/// quarter to the left, the right one a quarter to the right. Its face buttons by where they are
/// then (A on the right), SL the left shoulder and SR the right; its stick the left stick.
/// (As OpenSmash-Ultimate's `hle_padble.c` turns them.)
fn sideways<L>(pad: &mut Pad, s: &Session<L>, right: bool) {
    let Some(r) = s.report else { return };
    let held = |bit: u32| r.buttons & bit != 0;
    let raw = if right { proto::stick(&s.cal[0], r.rx, r.ry) } else { proto::stick(&s.cal[0], r.lx, r.ly) };
    let stick = if right { [raw[1], -raw[0]] } else { [-raw[1], raw[0]] };
    set_stick(pad, true, stick);
    let map: [(PadButton, u32); 7] = if right {
        [
            (PadButton::East, b::X),
            (PadButton::South, b::A),
            (PadButton::North, b::Y),
            (PadButton::West, b::B),
            (PadButton::LeftTrigger, b::SL_R),
            (PadButton::RightTrigger, b::SR_R),
            (PadButton::LeftThumb, b::RSTICK),
        ]
    } else {
        [
            (PadButton::East, b::DOWN),
            (PadButton::South, b::LEFT),
            (PadButton::North, b::RIGHT),
            (PadButton::West, b::UP),
            (PadButton::LeftTrigger, b::SL_L),
            (PadButton::RightTrigger, b::SR_L),
            (PadButton::LeftThumb, b::LSTICK),
        ]
    };
    for (to, bit) in map {
        pad.set_button(to, held(bit));
    }
    pad.set_button(PadButton::Start, held(if right { b::PLUS } else { b::MINUS }));
    pad.set_button(PadButton::Mode, right && held(b::HOME));
    // Its big shoulder button and its trigger are the one trigger it has.
    let (z, bits) = if right { (PadAxis::RightZ, b::R | b::ZR) } else { (PadAxis::LeftZ, b::L | b::ZL) };
    pad.set_axis(z, if r.buttons & bits != 0 { 1.0 } else { 0.0 });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{Sender, channel};

    /// A controller that answers every command at once, as a real one does, through the
    /// transport's queue.
    struct Fake {
        id: u32,
        pid: u16,
        events: Sender<Event>,
        written: Rc<RefCell<Vec<Vec<u8>>>>,
        vibrations: Rc<RefCell<u32>>,
    }

    impl Link for Fake {
        fn write_cmd(&self, d: &[u8]) -> bool {
            self.written.borrow_mut().push(d.to_vec());
            let mut reply = vec![d[0], 0x01, 0x01, d[3], 0, 0, 0, 0];
            if d[0] == proto::CMD_MEMORY {
                reply.extend_from_slice(&d[8..16]);
                let mut data = vec![0u8; usize::from(d[8])];
                if u32::from_le_bytes([d[12], d[13], d[14], d[15]]) == proto::ADDR_INFO {
                    data[2..16].copy_from_slice(b"XKW12345678901");
                    data[18..20].copy_from_slice(&proto::VENDOR_ID.to_le_bytes());
                    data[20..22].copy_from_slice(&self.pid.to_le_bytes());
                } else {
                    data.fill(0xFF);
                }
                reply.extend(data);
            }
            if d[0] != proto::CMD_LEDS {
                self.events.send(Event::Reply { link: self.id, data: reply }).unwrap();
            }
            true
        }
        fn write_vib(&self, _: &[u8]) -> bool {
            *self.vibrations.borrow_mut() += 1;
            true
        }
        fn start_input(&self) -> bool {
            true
        }
    }

    fn report(buttons: u32, gyro_z: i16) -> Vec<u8> {
        let mut d = vec![0u8; 63];
        d[4..8].copy_from_slice(&buttons.to_le_bytes());
        // Both sticks centred.
        d[10..13].copy_from_slice(&[0x00, 0x08, 0x80]);
        d[13..16].copy_from_slice(&[0x00, 0x08, 0x80]);
        d[0x34..0x36].copy_from_slice(&4096i16.to_le_bytes());
        d[0x3A..0x3C].copy_from_slice(&gyro_z.to_le_bytes());
        d
    }

    struct Rig {
        hub: Hub<Fake>,
        events: Sender<Event>,
        shared: Arc<Mutex<Shared>>,
        written: Rc<RefCell<Vec<Vec<u8>>>>,
        vibrations: Rc<RefCell<u32>>,
    }

    fn rig() -> Rig {
        let (events, heard) = channel();
        let shared = Arc::new(Mutex::new(Shared::new()));
        let hub = Hub::new(heard, [1, 2, 3, 4, 5, 6], shared.clone());
        Rig { hub, events, shared, written: Rc::default(), vibrations: Rc::default() }
    }

    impl Rig {
        fn connect(&mut self, id: u32, pid: u16, use_: Use) -> bool {
            let fake = Fake { id, pid, events: self.events.clone(), written: self.written.clone(), vibrations: self.vibrations.clone() };
            self.hub.add(id, u64::from(id), fake, pid, use_)
        }

        fn send(&mut self, id: u32, data: Vec<u8>) {
            self.events.send(Event::Report { link: id, data }).unwrap();
            self.hub.pump(0);
        }

        fn read(&self) -> Vec<Connected> {
            let mut out = Vec::new();
            lock(&self.shared).read(&mut out);
            out
        }
    }

    #[test]
    fn a_controller_in_sync_is_bonded_to_this_pc_and_one_that_woke_is_not() {
        let mut rig = rig();
        assert!(rig.connect(1, proto::PID_JOYCON_R, Use::Pair));
        let pairs = |w: &Vec<Vec<u8>>| w.iter().filter(|c| c[0] == proto::CMD_PAIR).count();
        assert_eq!(pairs(&rig.written.borrow()), 4, "host, two keys, done");
        let host = rig.written.borrow().iter().find(|c| c[0] == proto::CMD_PAIR).unwrap().clone();
        assert_eq!(&host[8..], &proto::pair_host_payload(&[1, 2, 3, 4, 5, 6]));
        rig.written.borrow_mut().clear();
        assert!(rig.connect(2, proto::PID_JOYCON_L, Use::Wake));
        assert_eq!(pairs(&rig.written.borrow()), 0);
    }

    #[test]
    fn two_joy_cons_make_one_controller_and_the_dominant_hands_one_points() {
        let mut rig = rig();
        assert!(rig.connect(1, proto::PID_JOYCON_L, Use::Wake));
        assert!(rig.connect(2, proto::PID_JOYCON_R, Use::Wake));
        // The left one turns; the right one lies still.
        rig.send(1, report(b::ZL | b::UP, 1000));
        rig.send(2, report(b::A, 0));
        let pads = rig.read();
        assert_eq!(pads.len(), 1, "one controller");
        let pad = &pads[0];
        assert_eq!(pad.name, "Joy-Con 2 (L+R)");
        assert!(pad.pad.button(PadButton::East) && pad.pad.button(PadButton::DPadUp) && pad.pad.axis(PadAxis::LeftZ) == 1.0);
        let still = pad.motion.unwrap().gyro.unwrap();
        assert!(still[1].abs() < 1e-6, "right-handed: the right Joy-Con points, and it is still: {still:?}");
        rig.hub.options.left_handed = true;
        rig.send(1, report(0, 1000));
        let turning = rig.read()[0].motion.unwrap().gyro.unwrap();
        assert!(turning[1] > 1.0, "left-handed: the left Joy-Con points: {turning:?}");
    }

    #[test]
    fn a_joy_con_alone_is_held_sideways() {
        let mut rig = rig();
        assert!(rig.connect(1, proto::PID_JOYCON_R, Use::Wake));
        // Held sideways, the right Joy-Con's X sits where A does, and SR is the right shoulder.
        rig.send(1, report(b::X | b::SR_R, 0));
        let pad = rig.read()[0].pad;
        assert!(pad.button(PadButton::East) && pad.button(PadButton::RightTrigger) && !pad.button(PadButton::North));
        assert_eq!(rig.read()[0].name, "Joy-Con 2 (R)");
    }

    #[test]
    fn a_joy_con_that_goes_leaves_its_mate_alone_and_the_last_one_takes_the_pad_away() {
        let mut rig = rig();
        assert!(rig.connect(1, proto::PID_JOYCON_L, Use::Wake));
        assert!(rig.connect(2, proto::PID_JOYCON_R, Use::Wake));
        rig.send(1, report(0, 0));
        rig.send(2, report(0, 0));
        rig.events.send(Event::Gone { link: 2 }).unwrap();
        rig.hub.pump(0);
        assert_eq!(rig.read()[0].name, "Joy-Con 2 (L)");
        rig.events.send(Event::Gone { link: 1 }).unwrap();
        rig.hub.pump(0);
        assert!(rig.read().is_empty());
    }

    #[test]
    fn advertisements_queue_controllers_in_sync_or_waking_toward_us_once() {
        let mut rig = rig();
        let mut advert = vec![0u8; 24];
        advert[3..5].copy_from_slice(&proto::VENDOR_ID.to_le_bytes());
        advert[5..7].copy_from_slice(&proto::PID_JOYCON_L.to_le_bytes());
        for _ in 0..3 {
            rig.events.send(Event::Advert { addr: 77, company: proto::COMPANY_ID, data: advert.clone() }).unwrap();
        }
        let mut other = advert.clone();
        other[10..16].copy_from_slice(&[9; 6]);
        rig.events.send(Event::Advert { addr: 78, company: proto::COMPANY_ID, data: other }).unwrap();
        rig.hub.pump(0);
        assert_eq!(rig.hub.next_pending(), Some((77, proto::PID_JOYCON_L, Use::Pair)));
        assert_eq!(rig.hub.next_pending(), None, "once, and not the one waking toward a Switch 2");
    }

    #[test]
    fn the_motors_run_while_the_game_reads_and_go_quiet_after() {
        let mut rig = rig();
        assert!(rig.connect(1, proto::PID_JOYCON_R, Use::Wake));
        rig.send(1, report(0, 0));
        rig.read();
        lock(&rig.shared).rumble(1.0, None);
        rig.hub.tick();
        assert_eq!(*rig.vibrations.borrow(), 1);
        lock(&rig.shared).rumble(0.0, None);
        for _ in 0..10 {
            rig.hub.tick();
        }
        assert_eq!(*rig.vibrations.borrow(), 4, "three silent packets, then nothing");
    }
}
