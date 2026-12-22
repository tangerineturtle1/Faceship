//! Switch 1 controllers (Joy-Con, Pro Controller) paired over classic Bluetooth by the game, as
//! Windows' own Bluetooth settings pair them: no visit to those settings. Ported from
//! OpenSmash-Ultimate's `runtime/hle_padbt.c` and the pairing half of `hle_padble.c`.
//!
//! While its option is on and the game may look (`super::may_inquire`: the settings menu open,
//! or no controller connected), a thread here asks the Bluetooth radio every few seconds which
//! devices near it are in pairing mode (an inquiry). One named as Nintendo names these -
//! "Joy-Con (L)", "Joy-Con (R)", "Pro Controller" - is a controller whose Sync button was just
//! pressed. It is paired through Windows.Devices.Enumeration's custom pairing, accepting the
//! "just works" question these controllers ask (they have no screen); where that is missing,
//! through the older Bluetooth API with a callback that says yes. Windows then installs it, and
//! SDL finds it as any other pad. From then on, as on the console, a press of any button wakes
//! the controller toward this PC.
//!
//! One that Windows has paired but that no longer connects is paired afresh when its Sync is
//! pressed: a paired controller that is not connected is listed at every inquiry, answering or
//! not, but Windows moves its "last seen" time only when it answers one, in pairing mode.

use super::{may_inquire, pair_switch1};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::BluetoothDevice;
use windows::Devices::Enumeration::{DevicePairingKinds, DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceInformationCustomPairing};
use windows::Foundation::TypedEventHandler;
use windows_future::{AsyncStatus, IAsyncInfo, IAsyncOperation};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{Interface, Ref, RuntimeType};
use windows_sys::Win32::Devices::Bluetooth::*;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, HANDLE};
use windows_sys::Win32::System::Time::SystemTimeToFileTime;

/// Each inquiry lasts this many 1.28 s units (3.84 s: a controller in Sync answers well within).
const INQUIRY: u8 = 3;
/// The rest between two inquiries.
const BETWEEN: Duration = Duration::from_secs(3);
/// A controller whose pairing failed is tried again after this long, if still in Sync.
const RETRY: Duration = Duration::from_secs(20);

/// The HID service, turned on after the older pairing.
const HID_SERVICE: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x00001124_0000_1000_8000_00805F9B34FB);

fn log(text: std::fmt::Arguments) {
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[input] {text}\n"));
}

/// Starts the pairing thread, once.
pub(super) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let started = std::thread::Builder::new().name("sb4-switch1-pairing".into()).spawn(run);
        if let Err(e) = started {
            log(format_args!("Switch 1 controllers' pairing would not start: {e}"));
        } else {
            log(format_args!("Switch 1 controllers: press a Joy-Con's or Pro Controller's Sync button to pair it"));
        }
    });
}

/// What kind of Switch 1 controller a device's name says it is.
fn switch1_kind(name: &str) -> Option<&'static str> {
    match name {
        "Joy-Con (L)" => Some("Joy-Con (L)"),
        "Joy-Con (R)" => Some("Joy-Con (R)"),
        "Pro Controller" => Some("Pro Controller"),
        _ => None,
    }
}

fn address_text(addr: u64) -> String {
    let b = addr.to_le_bytes();
    format!("{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", b[5], b[4], b[3], b[2], b[1], b[0])
}

fn name_of(d: &BLUETOOTH_DEVICE_INFO) -> String {
    let end = d.szName.iter().position(|&c| c == 0).unwrap_or(d.szName.len());
    String::from_utf16_lossy(&d.szName[..end])
}

fn device_info() -> BLUETOOTH_DEVICE_INFO {
    BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() }
}

/// Waits up to `ms` for a WinRT operation, and gives its result.
pub(super) fn wait<T: RuntimeType + 'static>(op: windows::core::Result<IAsyncOperation<T>>, ms: u64) -> Option<T> {
    let op = op.ok()?;
    let info: IAsyncInfo = op.cast().ok()?;
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        match info.Status().ok()? {
            AsyncStatus::Started if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            AsyncStatus::Started => {
                let _ = info.Cancel();
                return None;
            }
            AsyncStatus::Completed => return op.GetResults().ok(),
            _ => return None,
        }
    }
}

fn run() {
    // WinRT on this thread (the pairing's events come on WinRT's own).
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    // Paired ones that do not connect, with the "last seen" time Windows had for them; and
    // those tried lately.
    let mut seen: Vec<(u64, u64)> = Vec::new();
    let mut tried: Vec<(u64, Instant)> = Vec::new();
    loop {
        if !pair_switch1() || !may_inquire() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let params = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
        let mut radio: HANDLE = std::ptr::null_mut();
        let found = unsafe { BluetoothFindFirstRadio(&params, &mut radio) };
        if found.is_null() {
            // No radio now: a dongle unplugged, or Bluetooth off.
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        unsafe { BluetoothFindRadioClose(found) };
        inquire(radio, &mut seen, &mut tried);
        unsafe { CloseHandle(radio) };
        std::thread::sleep(BETWEEN);
    }
}

/// One inquiry: each Switch 1 controller in pairing mode is paired.
fn inquire(radio: HANDLE, seen: &mut Vec<(u64, u64)>, tried: &mut Vec<(u64, Instant)>) {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: 1,
        fReturnRemembered: 1,
        fReturnUnknown: 1,
        fReturnConnected: 0,
        fIssueInquiry: 1,
        cTimeoutMultiplier: INQUIRY,
        hRadio: radio,
    };
    let mut d = device_info();
    let find = unsafe { BluetoothFindFirstDevice(&search, &mut d) };
    if find.is_null() {
        return;
    }
    loop {
        let addr = unsafe { d.Address.Anonymous.ullLong };
        if let Some(kind) = switch1_kind(&name_of(&d))
            && d.fConnected == 0
        {
            if d.fAuthenticated != 0 {
                let mut time = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                unsafe { SystemTimeToFileTime(&d.stLastSeen, &mut time) };
                let last = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
                match seen.iter_mut().find(|(a, _)| *a == addr) {
                    None => {
                        seen.push((addr, last));
                        log(format_args!(
                            "{kind} {} is paired with Windows but not connected: a button press connects it; if it does not, press its Sync button and the game pairs it again",
                            address_text(addr)
                        ));
                    }
                    Some((_, before)) if *before != last => {
                        *before = last;
                        let removed = unsafe { BluetoothRemoveDevice(&d.Address) };
                        log(format_args!("{kind} {} answered in pairing mode: Windows' old pairing of it removed ({removed}), paired again", address_text(addr)));
                        if removed == ERROR_SUCCESS {
                            (d.fRemembered, d.fAuthenticated) = (0, 0);
                            pair(radio, &mut d, kind);
                        }
                    }
                    Some(_) => {}
                }
            } else {
                tried.retain(|(_, at)| at.elapsed() < RETRY);
                if !tried.iter().any(|(a, _)| *a == addr) {
                    tried.push((addr, Instant::now()));
                    pair(radio, &mut d, kind);
                }
            }
        }
        d = device_info();
        if unsafe { BluetoothFindNextDevice(find, &mut d) } == 0 {
            break;
        }
    }
    unsafe { BluetoothFindDeviceClose(find) };
}

/// One controller found in pairing mode: paired, as Windows' settings pair it, else the older
/// way.
fn pair(radio: HANDLE, d: &mut BLUETOOTH_DEVICE_INFO, kind: &str) {
    let addr = unsafe { d.Address.Anonymous.ullLong };
    let at = address_text(addr);
    match pair_winrt(addr) {
        Ok(status) if status == DevicePairingResultStatus::Paired || status == DevicePairingResultStatus::AlreadyPaired => {
            log(format_args!("{kind} {at} paired: from now on any of its buttons connects it"));
            return;
        }
        Ok(status) => {
            log(format_args!("{kind} {at}: pairing failed (status {}) - press its Sync button again", status.0));
            return;
        }
        Err(step) => log(format_args!("{kind} {at}: Windows' pairing stopped at {step}; trying the older pairing")),
    }
    let mut registration: isize = 0;
    let registered = unsafe { BluetoothRegisterForAuthenticationEx(d, &mut registration, Some(answer_yes), radio as *const _) };
    if registered != ERROR_SUCCESS {
        log(format_args!("{kind} {at}: pairing's answer not registered ({registered})"));
    }
    let result = unsafe { BluetoothAuthenticateDeviceEx(std::ptr::null_mut(), radio, d, std::ptr::null(), MITMProtectionNotRequiredGeneralBonding) };
    if registration != 0 {
        unsafe { BluetoothUnregisterAuthentication(registration) };
    }
    if result != ERROR_SUCCESS {
        log(format_args!("{kind} {at}: pairing failed ({result}) - press its Sync button again, or pair it in Windows' Bluetooth settings"));
        return;
    }
    let service = unsafe { BluetoothSetServiceState(radio, d, &HID_SERVICE, BLUETOOTH_SERVICE_ENABLE) };
    log(format_args!(
        "{kind} {at} paired (its controller service {}): from now on any of its buttons connects it",
        if service == ERROR_SUCCESS { "on" } else { "not turned on: Windows may still be installing it" }
    ));
}

/// Windows.Devices.Enumeration's custom pairing, accepting what the controller asks. The
/// result's status, or the step that failed.
fn pair_winrt(addr: u64) -> Result<DevicePairingResultStatus, &'static str> {
    let device = wait(BluetoothDevice::FromBluetoothAddressAsync(addr), 10_000).ok_or("opening it")?;
    let custom: DeviceInformationCustomPairing = device.DeviceInformation().and_then(|i| i.Pairing()).and_then(|p| p.Custom()).map_err(|_| "its pairing")?;
    let accept = TypedEventHandler::new(|_: Ref<DeviceInformationCustomPairing>, args: Ref<DevicePairingRequestedEventArgs>| {
        if let Some(args) = args.as_ref() {
            args.Accept()?;
        }
        Ok(())
    });
    let token = custom.PairingRequested(&accept).map_err(|_| "its pairing question")?;
    let result = wait(custom.PairAsync(DevicePairingKinds::ConfirmOnly), 30_000);
    let _ = custom.RemovePairingRequested(token);
    let _ = device.Close();
    result.ok_or("pairing")?.Status().map_err(|_| "pairing's result")
}

/// Pairing's question, asked by the older API with no window to ask the player in: yes to "just
/// works" and to a number to compare (these controllers have no screen), and to a passkey.
unsafe extern "system" fn answer_yes(radio: *const core::ffi::c_void, q: *const BLUETOOTH_AUTHENTICATION_CALLBACK_PARAMS) -> windows_sys::core::BOOL {
    let q = unsafe { &*q };
    let mut r = BLUETOOTH_AUTHENTICATE_RESPONSE { bthAddressRemote: q.deviceInfo.Address, authMethod: q.authenticationMethod, ..Default::default() };
    let value = unsafe { q.Anonymous.Numeric_Value };
    if q.authenticationMethod == BLUETOOTH_AUTHENTICATION_METHOD_NUMERIC_COMPARISON {
        r.Anonymous.numericCompInfo = BLUETOOTH_NUMERIC_COMPARISON_INFO { NumericValue: value };
    } else if q.authenticationMethod == BLUETOOTH_AUTHENTICATION_METHOD_PASSKEY || q.authenticationMethod == BLUETOOTH_AUTHENTICATION_METHOD_PASSKEY_NOTIFICATION {
        r.Anonymous.passkeyInfo = BLUETOOTH_PASSKEY_INFO { passkey: value };
    }
    let e = unsafe { BluetoothSendAuthenticationResponseEx(radio as HANDLE, &r) };
    log(format_args!("Bluetooth pairing asked by method {}: answered yes ({e})", q.authenticationMethod));
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nintendos_names_are_switch_1_controllers() {
        assert_eq!(switch1_kind("Joy-Con (L)"), Some("Joy-Con (L)"));
        assert_eq!(switch1_kind("Pro Controller"), Some("Pro Controller"));
        assert_eq!(switch1_kind("Xbox Wireless Controller"), None);
        assert_eq!(address_text(0x0000_98B6_E912_3456), "98:B6:E9:12:34:56");
    }
}
