//! The Switch 2 controllers' Bluetooth LE protocol (Joy-Con 2 left and right, Pro Controller 2):
//! what their advertisements say, how a command is framed, what an input report holds, and how
//! their sticks and motion sensors are read. Pure, so the tests check it on any machine.
//!
//! Ported from mkw-recomp's `runtime/input/switch2_proto.h` (itself from seedds/mkw-neo, MIT),
//! which was written from the community's reverse engineering of the controllers
//! (ndeadly/switch2_controller_research, Nadeflore/switch2-controllers and others) and measured
//! there on a left and a right Joy-Con 2. The figures and their reasons are kept as it gives
//! them.

/// Nintendo's Bluetooth company id, before the manufacturer data of an advertisement.
pub const COMPANY_ID: u16 = 0x0553;
pub const VENDOR_ID: u16 = 0x057E;
pub const PID_JOYCON_R: u16 = 0x2066;
pub const PID_JOYCON_L: u16 = 0x2067;
pub const PID_PRO: u16 = 0x2069;

/// GATT characteristics of the proprietary service. Every write is a write without response.
/// Input: notifications of 63-byte reports. Command: commands. Reply: the commands' replies.
pub const UUID_INPUT: u128 = 0xAB7DE9BE_89FE_49AD_828F_118F09DF7FD2;
pub const UUID_CMD: u128 = 0x649D4AC9_8EB7_4E6C_AF44_1EA54FE5F005;
pub const UUID_REPLY: u128 = 0xC765A961_D9D8_4D36_A20A_5315B111836A;
/// A descriptor on the input characteristic: the console writes 85 00 to it before turning the
/// reports on, which takes the controller off its slow idle rate.
pub const UUID_RATE_DESCRIPTOR: u128 = 0x679D5510_5A24_4DEE_9557_95DF80486ECB;
pub const RATE_PAYLOAD: [u8; 2] = [0x85, 0x00];
/// Each controller's vibration characteristic.
pub const UUID_VIB_JOYCON_R: u128 = 0xFA19B0FB_CD1F_46A7_84A1_BBB09E00C149;
pub const UUID_VIB_JOYCON_L: u128 = 0x289326CB_A471_485D_A8F4_240C14F18241;
pub const UUID_VIB_PRO: u128 = 0xCC483F51_9258_427D_A939_630C31F72B05;

pub const CMD_MEMORY: u8 = 0x02;
pub const CMD_LEDS: u8 = 0x09;
pub const CMD_FEATURE: u8 = 0x0C;
pub const CMD_PAIR: u8 = 0x15;
pub const SUB_MEMORY_READ: u8 = 0x04;
pub const SUB_LEDS_SET: u8 = 0x07;
pub const SUB_FEATURE_SET: u8 = 0x02;
pub const SUB_FEATURE_ENABLE: u8 = 0x04;
pub const SUB_PAIR_HOST: u8 = 0x01;
pub const SUB_PAIR_KEY1: u8 = 0x04;
pub const SUB_PAIR_KEY2: u8 = 0x02;
pub const SUB_PAIR_DONE: u8 = 0x03;
/// The features the console turns on: buttons, sticks, motion, battery and the magnetometer
/// (every bit makes a Joy-Con 2 report phantom ZL and ZR).
pub const FEATURES: u8 = 0x01 | 0x02 | 0x04 | 0x20 | 0x80;

pub const ADDR_INFO: u32 = 0x0001_3000;
pub const ADDR_GYRO_CAL: u32 = 0x0001_3040;
pub const ADDR_FACTORY_STICK1: u32 = 0x0001_30A8;
pub const ADDR_FACTORY_STICK2: u32 = 0x0001_30E8;
pub const ADDR_USER_STICK1: u32 = 0x001F_C042;
pub const ADDR_USER_STICK2: u32 = 0x001F_C062;

/// Raw button bits of a report (little endian at offset 4). A right Joy-Con's rail buttons are
/// 0x10 (SR) and 0x20 (SL), a left one's 0x100000 (SR) and 0x200000 (SL).
pub mod button {
    pub const Y: u32 = 0x1;
    pub const X: u32 = 0x2;
    pub const B: u32 = 0x4;
    pub const A: u32 = 0x8;
    pub const SR_R: u32 = 0x10;
    pub const SL_R: u32 = 0x20;
    pub const R: u32 = 0x40;
    pub const ZR: u32 = 0x80;
    pub const MINUS: u32 = 0x100;
    pub const PLUS: u32 = 0x200;
    pub const RSTICK: u32 = 0x400;
    pub const LSTICK: u32 = 0x800;
    pub const HOME: u32 = 0x1000;
    pub const CAPTURE: u32 = 0x2000;
    pub const DOWN: u32 = 0x10000;
    pub const UP: u32 = 0x20000;
    pub const RIGHT: u32 = 0x40000;
    pub const LEFT: u32 = 0x80000;
    pub const SR_L: u32 = 0x100000;
    pub const SL_L: u32 = 0x200000;
    pub const L: u32 = 0x400000;
    pub const ZL: u32 = 0x800000;
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

/// One input report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// The controller's own clock, in milliseconds.
    pub clock_ms: u32,
    pub buttons: u32,
    /// The two sticks' raw 12-bit positions (a Joy-Con's one stick is in its side's pair).
    pub lx: u16,
    pub ly: u16,
    pub rx: u16,
    pub ry: u16,
    /// Acceleration x, y, z, then rotation x, y, z, in counts.
    pub raw: [i16; 6],
}

/// A 63-byte input notification (longer ones on the same characteristic carry sound).
pub fn parse_report(d: &[u8]) -> Option<Report> {
    if d.len() < 0x3C || d.len() > 0x50 {
        return None;
    }
    let packed = |at: usize| u32::from(d[at]) | u32::from(d[at + 1]) << 8 | u32::from(d[at + 2]) << 16;
    let (a, b) = (packed(10), packed(13));
    let mut raw = [0i16; 6];
    for (i, v) in raw.iter_mut().enumerate() {
        *v = u16_at(d, 0x30 + 2 * i) as i16;
    }
    Some(Report {
        clock_ms: u32_at(d, 0),
        buttons: u32_at(d, 4),
        lx: (a & 0xFFF) as u16,
        ly: (a >> 12) as u16,
        rx: (b & 0xFFF) as u16,
        ry: (b >> 12) as u16,
        raw,
    })
}

/// A command frame: command, 0x91, 0x01 (Bluetooth), subcommand, 0, payload length, 0, 0, then
/// the payload.
pub fn command(cmd: u8, sub: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![cmd, 0x91, 0x01, sub, 0, payload.len() as u8, 0, 0];
    out.extend_from_slice(payload);
    out
}

/// A memory read's payload: length, 0x7E, 0, 0, the address. The reply is the 8-byte header,
/// those 8 bytes echoed, then the data.
pub fn memory_payload(len: u8, addr: u32) -> [u8; 8] {
    let a = addr.to_le_bytes();
    [len, 0x7E, 0, 0, a[0], a[1], a[2], a[3]]
}
pub const REPLY_DATA: usize = 16;

/// A reply is to command `cmd` when it starts with it and its second byte is 1 (done) or 2.
pub fn reply_is(d: &[u8], cmd: u8) -> bool {
    d.len() >= 8 && d[0] == cmd && (d[1] == 1 || d[1] == 2)
}

/// An advertisement's manufacturer data (after the company id): the controller, and the host it
/// wakes toward (all zero while its Sync is held: pairing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advert {
    pub pid: u16,
    pub pairing: bool,
    pub host: [u8; 6],
}

pub fn parse_advert(d: &[u8]) -> Option<Advert> {
    if d.len() < 16 {
        return None;
    }
    let (vid, pid) = (u16_at(d, 3), u16_at(d, 5));
    let mut host = [0u8; 6];
    host.copy_from_slice(&d[10..16]);
    let ours = vid == VENDOR_ID && matches!(pid, PID_PRO | PID_JOYCON_L | PID_JOYCON_R);
    ours.then_some(Advert { pid, pairing: host == [0; 6], host })
}

/// What the host does with an advertisement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Woke toward another host (a Switch 2 nearby): left alone.
    Ignore,
    /// Woke toward this one: connected.
    Wake,
    /// In pairing mode: connected and bonded to this host, so its buttons wake it toward here.
    Pair,
}

/// `host`: this PC's Bluetooth address, little endian.
pub fn advert_use(a: &Advert, host: &[u8; 6]) -> Use {
    if a.pairing {
        Use::Pair
    } else if a.host == *host {
        Use::Wake
    } else {
        Use::Ignore
    }
}

/// Bonding, the console's 0x15 commands in turn: this host's address (twice), two keys of the
/// host's choosing, then done. Fresh random keys work; nothing uses them afterwards.
pub fn pair_host_payload(host: &[u8; 6]) -> [u8; 14] {
    let mut out = [0u8; 14];
    out[1] = 0x02;
    out[2..8].copy_from_slice(host);
    out[8..14].copy_from_slice(host);
    out
}

pub fn pair_key_payload(key: &[u8; 16]) -> [u8; 17] {
    let mut out = [0u8; 17];
    out[1..].copy_from_slice(key);
    out
}

/// The controller's info block (0x40 bytes at [`ADDR_INFO`]): its vendor and product ids, and
/// its serial.
pub fn parse_info(d: &[u8]) -> Option<(u16, u16, String)> {
    if d.len() < 0x16 {
        return None;
    }
    let serial = d[2..16].iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { '?' }).collect();
    Some((u16_at(d, 18), u16_at(d, 20), serial))
}

/// A stick's calibration: its centre, and how far it travels above and below it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickCal {
    pub cx: f32,
    pub cy: f32,
    pub maxx: f32,
    pub maxy: f32,
    pub minx: f32,
    pub miny: f32,
}

impl Default for StickCal {
    fn default() -> Self {
        StickCal { cx: 2048.0, cy: 2048.0, maxx: 1200.0, maxy: 1200.0, minx: 1200.0, miny: 1200.0 }
    }
}

/// 11 bytes of stick calibration, three packed 12-bit pairs; `None` when blank or implausible.
pub fn parse_stick_cal(d: &[u8]) -> Option<StickCal> {
    if d.len() < 9 || d[..3] == [0xFF; 3] {
        return None;
    }
    let packed = |at: usize| u32::from(d[at]) | u32::from(d[at + 1]) << 8 | u32::from(d[at + 2]) << 16;
    let (p, q, r) = (packed(0), packed(3), packed(6));
    let lo = |v: u32| (v & 0xFFF) as f32;
    let hi = |v: u32| (v >> 12) as f32;
    let cal = StickCal { cx: lo(p), cy: hi(p), maxx: lo(q), maxy: hi(q), minx: lo(r), miny: hi(r) };
    [cal.maxx, cal.maxy, cal.minx, cal.miny].iter().all(|&v| v > 100.0).then_some(cal)
}

/// Raw counts around the centre that read as the stick at rest.
const DEADZONE: f32 = 40.0;

/// A stick's raw position as -1 to 1, x right and y up.
pub fn stick(cal: &StickCal, x: u16, y: u16) -> [f32; 2] {
    let axis = |v: f32, centre: f32, up: f32, down: f32| {
        let s = v - centre;
        if s > DEADZONE {
            (s / up).min(1.0)
        } else if s < -DEADZONE {
            -(-s / down).min(1.0)
        } else {
            0.0
        }
    };
    [axis(f32::from(x), cal.cx, cal.maxx, cal.minx), axis(f32::from(y), cal.cy, cal.maxy, cal.miny)]
}

/// The player lights the console shows for players 1 to 8.
pub const LED_PATTERN: [u8; 8] = [0x01, 0x03, 0x07, 0x0F, 0x09, 0x05, 0x0D, 0x06];

/// Counts to g, and to radians a second (0.0607 degrees a second a count, measured).
const ACCEL_G: f32 = 1.0 / 4096.0;
const GYRO_RAD: f32 = 0.0607 * std::f32::consts::PI / 180.0;

/// How a controller is held, which turns its sensors' axes: for each of the Switch frame's
/// acceleration x, y, z and rotation x, y, z, the raw channel (1 to 6: accel x y z, gyro x y z),
/// negative where it runs the other way. Measured on a right Joy-Con 2 held upright (pair:
/// the identity for rotation, the push the other way for gravity); a Joy-Con alone is held
/// sideways, the right one with its top to the left and the left one with its top to the right.
/// A left Joy-Con 2 upright is taken to be as the right one (the two alone differ by the half
/// turn between how they are held, so their sensors lie alike in their shells).
pub const MAP_UPRIGHT: [i8; 6] = [-1, -2, -3, 4, 5, 6];
pub const MAP_RIGHT_SIDEWAYS: [i8; 6] = [2, -1, -3, -5, 4, 6];
pub const MAP_LEFT_SIDEWAYS: [i8; 6] = [-2, 1, -3, 5, -4, 6];
/// Not measured: the Pro Controller 1's.
pub const MAP_PRO: [i8; 6] = [2, -1, -3, -5, 4, 6];

/// A report's motion, as [`crate::Motion`] has it: rotation in radians a second and the push in
/// g, about the pad's own axes as SDL gives them (x right, y up out of its face, z toward the
/// player). `bias`: the gyro's offset at rest, in counts.
pub fn motion(raw: &[i16; 6], map: &[i8; 6], bias: Option<[f32; 3]>) -> ([f32; 3], [f32; 3]) {
    let mut v = [0f32; 6];
    for (i, out) in v.iter_mut().enumerate() {
        let c = map[i].unsigned_abs() as usize;
        let sign = if map[i] < 0 { -1.0 } else { 1.0 };
        let off = if c > 3 { bias.map_or(0.0, |b| b[c - 4]) } else { 0.0 };
        *out = sign * (f32::from(raw[c - 1]) - off) * if i < 3 { ACCEL_G } else { GYRO_RAD };
    }
    // The Switch frame (x right, y forward, z up; gravity reads down) to SDL's.
    let accel = [-v[0], -v[2], v[1]];
    let gyro = [v[3], v[5], -v[4]];
    (gyro, accel)
}

/// The gyro's offset at rest, learnt from about a second of reports in which neither sensor
/// moves much (a Joy-Con 2 at rest reads about 1.3 degrees a second off).
#[derive(Clone, Copy, Debug, Default)]
pub struct Rest {
    n: u32,
    sum: [i32; 3],
    gmin: [i16; 3],
    gmax: [i16; 3],
    amin: [i16; 3],
    amax: [i16; 3],
    pub bias: Option<[f32; 3]>,
}

const REST_N: u32 = 33;

impl Rest {
    pub fn update(&mut self, raw: &[i16; 6]) {
        if self.n == 0 {
            self.sum = [0; 3];
            for i in 0..3 {
                (self.gmin[i], self.gmax[i]) = (raw[3 + i], raw[3 + i]);
                (self.amin[i], self.amax[i]) = (raw[i], raw[i]);
            }
        }
        for i in 0..3 {
            self.sum[i] += i32::from(raw[3 + i]);
            self.gmin[i] = self.gmin[i].min(raw[3 + i]);
            self.gmax[i] = self.gmax[i].max(raw[3 + i]);
            self.amin[i] = self.amin[i].min(raw[i]);
            self.amax[i] = self.amax[i].max(raw[i]);
            if i32::from(self.gmax[i]) - i32::from(self.gmin[i]) > 100 || i32::from(self.amax[i]) - i32::from(self.amin[i]) > 300 {
                self.n = 0;
                return;
            }
        }
        self.n += 1;
        if self.n < REST_N {
            return;
        }
        self.n = 0;
        let mean = self.sum.map(|s| s as f32 / REST_N as f32);
        // Past some 4 degrees a second it is a slow turn, not rest.
        if mean.iter().any(|m| m.abs() > 60.0) {
            return;
        }
        self.bias = Some(match self.bias {
            Some(b) => [0, 1, 2].map(|i| 0.5 * b[i] + 0.5 * mean[i]),
            None => mean,
        });
    }
}

/// The factory gyro offset (16 bytes at [`ADDR_GYRO_CAL`]: a temperature, then x, y, z in
/// radians a second), in counts at 0.070 degrees a second a count. Only a right Joy-Con 2's is
/// taken: a left one's reads about the opposite of its offset at rest.
pub fn parse_gyro_cal(d: &[u8], pid: u16) -> Option<[f32; 3]> {
    if pid != PID_JOYCON_R || d.len() < 16 {
        return None;
    }
    let f = |i: usize| f32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]);
    let mut off = [0f32; 3];
    for (i, o) in off.iter_mut().enumerate() {
        let dps = f(1 + i).to_degrees();
        if !dps.is_finite() || dps.abs() > 5.0 {
            return None;
        }
        *o = dps / 0.070;
    }
    f(0).is_finite().then_some(off)
}

/// One vibration sample: two bands, each a frequency code and an amplitude (0 to 1023).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Haptic {
    pub lf_code: u16,
    pub lf_amp: u16,
    pub hf_code: u16,
    pub hf_amp: u16,
}

/// Hertz to the controller's frequency code: 96 steps an octave, code 333 at 110 Hz.
pub fn freq_code(hz: f32) -> u16 {
    let hz = hz.clamp(9.935, 16034.0);
    (96.0 * hz.log2() - 318.010_53).round().clamp(0.0, 1023.0) as u16
}

impl Haptic {
    /// Two motors' strengths (0 to 1), the low one played at 160 Hz and the high at 320 Hz, kept
    /// under the console's limit for one sample.
    pub fn from_levels(low: f32, high: f32) -> Haptic {
        let (low, high) = (low.clamp(0.0, 1.0), high.clamp(0.0, 1.0));
        let k = if low + high > 1.0 { 0.98 / (low + high) } else { 0.98 };
        let amp = |a: f32| (a * k * 1023.0).round() as u16;
        Haptic { lf_code: freq_code(160.0), lf_amp: amp(low), hf_code: freq_code(320.0), hf_amp: amp(high) }
    }

    pub fn on(&self) -> bool {
        self.lf_amp != 0 || self.hf_amp != 0
    }

    fn pack(&self) -> [u8; 5] {
        let x = u64::from(self.lf_code & 0x3FF)
            | u64::from(self.lf_amp & 0x3FF) << 10
            | u64::from(self.hf_code & 0x3FF) << 20
            | u64::from(self.hf_amp & 0x3FF) << 30;
        let b = x.to_le_bytes();
        [b[0], b[1], b[2], b[3], b[4]]
    }
}

/// A vibration packet: a zero byte, then two blocks (a Joy-Con 2 plays the first, a Pro
/// Controller 2 one in each grip) of three 5 ms samples each.
pub fn rumble_packet(v: &Haptic, seq: u8) -> [u8; 33] {
    let mut out = [0u8; 33];
    let mut o = 1;
    for _ in 0..2 {
        out[o] = 0x40 | 3 << 4 | (seq & 0x0F);
        o += 1;
        for _ in 0..3 {
            out[o..o + 5].copy_from_slice(&v.pack());
            o += 5;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_bytes() -> Vec<u8> {
        let mut d = vec![0u8; 63];
        d[0..4].copy_from_slice(&1234u32.to_le_bytes());
        d[4..8].copy_from_slice(&(button::A | button::ZL | 0xE000_0000).to_le_bytes());
        // Left stick 0x123 across, 0x456 up; right stick 0x789, 0xABC.
        d[10..13].copy_from_slice(&[0x23, 0x61, 0x45]);
        d[13..16].copy_from_slice(&[0x89, 0xC7, 0xAB]);
        for (i, v) in [100i16, -200, 4096, 5, -6, 7].iter().enumerate() {
            d[0x30 + 2 * i..0x32 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        d
    }

    #[test]
    fn a_report_gives_its_clock_buttons_sticks_and_sensors() {
        let r = parse_report(&report_bytes()).unwrap();
        assert_eq!((r.clock_ms, r.buttons & 0xFFFFFF), (1234, button::A | button::ZL));
        assert_eq!((r.lx, r.ly, r.rx, r.ry), (0x123, 0x456, 0x789, 0xABC));
        assert_eq!(r.raw, [100, -200, 4096, 5, -6, 7]);
        assert_eq!(parse_report(&[0; 20]), None, "too short");
        assert_eq!(parse_report(&[0; 200]), None, "sound, not a report");
    }

    #[test]
    fn commands_and_memory_reads_are_framed_as_the_console_frames_them() {
        assert_eq!(command(CMD_LEDS, SUB_LEDS_SET, &[1, 0, 0, 0]), [0x09, 0x91, 0x01, 0x07, 0, 4, 0, 0, 1, 0, 0, 0]);
        assert_eq!(memory_payload(0x40, ADDR_INFO), [0x40, 0x7E, 0, 0, 0x00, 0x30, 0x01, 0x00]);
        assert!(reply_is(&[0x02, 0x01, 0, 0, 0, 0, 0, 0], CMD_MEMORY));
        assert!(!reply_is(&[0x02, 0x00, 0, 0, 0, 0, 0, 0], CMD_MEMORY));
        assert!(!reply_is(&[0x09, 0x01, 0, 0, 0, 0, 0, 0], CMD_MEMORY));
    }

    #[test]
    fn an_advertisement_says_which_controller_and_whether_it_pairs_or_wakes_toward_us() {
        let mut d = vec![0u8; 24];
        d[3..5].copy_from_slice(&VENDOR_ID.to_le_bytes());
        d[5..7].copy_from_slice(&PID_JOYCON_L.to_le_bytes());
        let a = parse_advert(&d).unwrap();
        assert_eq!((a.pid, a.pairing), (PID_JOYCON_L, true));
        let us = [1, 2, 3, 4, 5, 6];
        assert_eq!(advert_use(&a, &us), Use::Pair);
        d[10..16].copy_from_slice(&us);
        assert_eq!(advert_use(&parse_advert(&d).unwrap(), &us), Use::Wake);
        assert_eq!(advert_use(&parse_advert(&d).unwrap(), &[9; 6]), Use::Ignore, "a Switch 2 nearby");
        d[5..7].copy_from_slice(&0x2009u16.to_le_bytes());
        assert_eq!(parse_advert(&d), None, "not a Switch 2 controller");
    }

    #[test]
    fn bonding_names_this_host_twice_and_sends_each_key_after_a_zero() {
        let host = [0xA, 0xB, 0xC, 0xD, 0xE, 0xF];
        assert_eq!(pair_host_payload(&host), [0, 2, 0xA, 0xB, 0xC, 0xD, 0xE, 0xF, 0xA, 0xB, 0xC, 0xD, 0xE, 0xF]);
        let key = pair_key_payload(&[7; 16]);
        assert_eq!((key[0], key[1], key[16]), (0, 7, 7));
    }

    #[test]
    fn a_stick_reads_from_its_calibration_with_a_deadzone() {
        // Centre 2000, 2100; travel 1000 everywhere.
        let packed = |a: u32, b: u32| {
            let v = a | b << 12;
            [v as u8, (v >> 8) as u8, (v >> 16) as u8]
        };
        let mut d = Vec::new();
        d.extend(packed(2000, 2100));
        d.extend(packed(1000, 1000));
        d.extend(packed(1000, 1000));
        d.extend([0, 0]);
        let cal = parse_stick_cal(&d).unwrap();
        assert_eq!(stick(&cal, 2000, 2100), [0.0, 0.0]);
        assert_eq!(stick(&cal, 2020, 2080), [0.0, 0.0], "within the deadzone");
        assert_eq!(stick(&cal, 2500, 1100), [0.5, -1.0]);
        assert_eq!(stick(&cal, 4000, 4000), [1.0, 1.0], "past the rim");
        assert_eq!(parse_stick_cal(&[0xFF; 11]), None, "blank");
    }

    #[test]
    fn upright_motion_comes_out_in_sdls_axes() {
        // Lying face up and still: gravity reads down the Switch frame's z, which is SDL's up.
        let (gyro, accel) = motion(&[0, 0, 4096, 0, 0, 0], &MAP_UPRIGHT, None);
        assert_eq!((gyro, accel), ([0.0; 3], [0.0, 1.0, 0.0]));
        // Turning left about the up axis is gyro z on the Joy-Con, y (yaw) in SDL's.
        let (gyro, _) = motion(&[0, 0, 0, 0, 0, 1000], &MAP_UPRIGHT, None);
        assert!(gyro[1] > 1.0 && gyro[0] == 0.0 && gyro[2] == 0.0, "{gyro:?}");
        // An offset learnt at rest is taken off.
        let (gyro, _) = motion(&[0, 0, 0, 0, 0, 20], &MAP_UPRIGHT, Some([0.0, 0.0, 20.0]));
        assert_eq!(gyro, [0.0; 3]);
    }

    #[test]
    fn the_gyro_offset_is_learnt_from_a_second_at_rest_and_not_from_a_slow_turn() {
        let mut rest = Rest::default();
        for _ in 0..REST_N {
            rest.update(&[0, 0, 4096, 20, -18, 6]);
        }
        assert_eq!(rest.bias, Some([20.0, -18.0, 6.0]));
        let mut turning = Rest::default();
        for _ in 0..REST_N {
            turning.update(&[0, 0, 4096, 500, 0, 0]);
        }
        assert_eq!(turning.bias, None);
        let mut moving = Rest::default();
        for i in 0..REST_N {
            moving.update(&[0, 0, 4096, if i % 2 == 0 { 300 } else { -300 }, 0, 0]);
        }
        assert_eq!(moving.bias, None);
    }

    #[test]
    fn only_a_right_joy_cons_factory_gyro_offset_is_taken() {
        let mut d = [0u8; 16];
        for (i, v) in [25.0f32, 0.001, -0.002, 0.0].iter().enumerate() {
            d[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        let off = parse_gyro_cal(&d, PID_JOYCON_R).unwrap();
        assert!((off[0] - 0.001f32.to_degrees() / 0.070).abs() < 1e-4);
        assert_eq!(parse_gyro_cal(&d, PID_JOYCON_L), None);
        d[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        assert_eq!(parse_gyro_cal(&d, PID_JOYCON_R), None, "57 degrees a second is no offset");
    }

    #[test]
    fn rumble_is_coded_as_the_console_codes_it() {
        assert_eq!(freq_code(110.0), 333);
        assert_eq!(freq_code(220.0), 429);
        let v = Haptic::from_levels(1.0, 1.0);
        assert_eq!((v.lf_amp, v.hf_amp), (501, 501), "both bands together kept under the limit");
        assert!(!Haptic::from_levels(0.0, 0.0).on());
        let p = rumble_packet(&v, 0x13);
        assert_eq!((p[0], p[1], p[17]), (0, 0x73, 0x73));
    }
}
