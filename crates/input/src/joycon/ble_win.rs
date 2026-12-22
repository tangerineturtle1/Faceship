//! Switch 2 controllers over Bluetooth LE on Windows: the transport under [`super::hub`]. An
//! advertisement watcher hears Nintendo's manufacturer data; a controller in Sync, or one waking
//! toward this PC, is opened from its address, its GATT characteristics found by their ids (read
//! uncached: that read is what connects it), its replies and reports taken as notifications and
//! its commands written without response. Ported from mkw-recomp's `switch2_win.c`.
//!
//! WinRT raises its events on its own thread pool: the handlers only queue them, and this
//! module's thread hands them to the hub, so the hub sees one thread. While the option is off,
//! the watcher stops and every controller is let go.

use super::hub::{Event, Hub, Link, Shared};
use super::pair_win::wait;
use super::proto::{self, Use};
use super::{connect_switch2, left_handed};
use std::cell::Cell;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus, GattDeviceService, GattValueChangedEventArgs,
    GattWriteOption,
};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice, BluetoothLEPreferredConnectionParameters, BluetoothLEPreferredConnectionParametersRequest};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{GUID, IInspectable, Ref};

/// How often the motors and player lights are seen to.
const TICK: Duration = Duration::from_millis(15);

fn log(text: std::fmt::Arguments) {
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[input] {text}\n"));
}

/// Starts the transport's thread, once.
pub(super) fn start(shared: Arc<Mutex<Shared>>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        if let Err(e) = std::thread::Builder::new().name("sb4-switch2-controllers".into()).spawn(move || run(shared)) {
            log(format_args!("Switch 2 controllers off: no thread ({e})"));
        }
    });
}

fn bytes(buffer: &IBuffer) -> Vec<u8> {
    let read = || -> windows::core::Result<Vec<u8>> {
        let mut out = vec![0u8; buffer.Length()? as usize];
        DataReader::FromBuffer(buffer)?.ReadBytes(&mut out)?;
        Ok(out)
    };
    read().unwrap_or_default()
}

fn buffer(d: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(d)?;
    writer.DetachBuffer()
}

/// This PC's Bluetooth address (little endian, what controllers wake toward), if its adapter does
/// Bluetooth LE.
fn adapter() -> Result<[u8; 6], &'static str> {
    let adapter = wait(BluetoothAdapter::GetDefaultAsync(), 5000).ok_or("no Bluetooth adapter")?;
    if !adapter.IsLowEnergySupported().unwrap_or(false) {
        return Err("the Bluetooth adapter does not do Bluetooth LE");
    }
    let addr = adapter.BluetoothAddress().map_err(|_| "the Bluetooth adapter has no address")?;
    let b = addr.to_le_bytes();
    Ok([b[0], b[1], b[2], b[3], b[4], b[5]])
}

fn watch(events: &Sender<Event>) -> windows::core::Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    // Active: the scan response too.
    watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
    let events = events.clone();
    let heard = TypedEventHandler::new(move |_: Ref<BluetoothLEAdvertisementWatcher>, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
        let Some(args) = args.as_ref() else { return Ok(()) };
        let addr = args.BluetoothAddress()?;
        for data in args.Advertisement()?.ManufacturerData()? {
            let company = data.CompanyId()?;
            if company == proto::COMPANY_ID {
                let _ = events.send(Event::Advert { addr, company, data: bytes(&data.Data()?) });
            }
        }
        Ok(())
    });
    watcher.Received(&heard)?;
    watcher.Start()?;
    Ok(watcher)
}

fn run(shared: Arc<Mutex<Shared>>) {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let host = match adapter() {
        Ok(host) => host,
        Err(why) => return log(format_args!("Switch 2 controllers off: {why}")),
    };
    let (events, heard) = channel();
    let mut hub: Hub<WinLink> = Hub::new(heard, host, shared);
    let mut watcher: Option<BluetoothLEAdvertisementWatcher> = None;
    let mut next_id = 1u32;
    let mut next_tick = Instant::now();
    loop {
        if !connect_switch2() {
            if let Some(w) = watcher.take() {
                let _ = w.Stop();
                hub.clear();
                log(format_args!("Switch 2 controllers: no longer looked for"));
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if watcher.is_none() {
            match watch(&events) {
                Ok(w) => {
                    watcher = Some(w);
                    let h = host;
                    log(format_args!(
                        "Switch 2 controllers: looking for them (adapter {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}); hold Sync on one to pair it",
                        h[5], h[4], h[3], h[2], h[1], h[0]
                    ));
                }
                Err(e) => {
                    log(format_args!("Switch 2 controllers: Bluetooth LE scanning refused, is Bluetooth on? ({e})"));
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            }
        }
        hub.options.left_handed = left_handed();
        hub.pump(5);
        if Instant::now() >= next_tick {
            hub.tick();
            next_tick = Instant::now() + TICK;
        }
        if let Some((addr, pid, use_)) = hub.next_pending() {
            let id = next_id;
            next_id += 1;
            log(format_args!(
                "Switch 2 controller {addr:012X} (product {pid:#06x}) {}, connecting",
                if use_ == Use::Pair { "in Sync" } else { "woke toward this PC" }
            ));
            match WinLink::open(id, addr, &events) {
                Ok(link) => {
                    hub.add(id, addr, link, pid, use_);
                }
                Err(why) => hub.give_up(addr, why),
            }
        }
    }
}

/// One controller, connected. Dropping it disconnects it.
struct WinLink {
    id: u32,
    device: BluetoothLEDevice,
    services: Vec<GattDeviceService>,
    cmd: GattCharacteristic,
    reply: GattCharacteristic,
    input: GattCharacteristic,
    vib: Option<GattCharacteristic>,
    status_token: i64,
    reply_token: i64,
    input_token: Cell<Option<i64>>,
    /// Windows 11's throughput-optimised connection, held for the link's life (on Windows'
    /// default interval a Pro Controller 2 lagged noticeably: mkw-recomp discussion #113).
    fast: Option<BluetoothLEPreferredConnectionParametersRequest>,
    events: Sender<Event>,
}

impl WinLink {
    fn open(id: u32, addr: u64, events: &Sender<Event>) -> Result<WinLink, &'static str> {
        let device = wait(BluetoothLEDevice::FromBluetoothAddressAsync(addr), 10_000).ok_or("Windows did not open it")?;
        let gone = events.clone();
        let status = TypedEventHandler::new(move |sender: Ref<BluetoothLEDevice>, _: Ref<IInspectable>| {
            if let Some(device) = sender.as_ref()
                && device.ConnectionStatus()? == BluetoothConnectionStatus::Disconnected
            {
                let _ = gone.send(Event::Gone { link: id });
            }
            Ok(())
        });
        let status_token = device.ConnectionStatusChanged(&status).unwrap_or(0);
        let close = |device: &BluetoothLEDevice| {
            let _ = device.RemoveConnectionStatusChanged(status_token);
            let _ = device.Close();
        };
        let Some(found) = wait(device.GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached), 20_000)
            .filter(|r| r.Status().is_ok_and(|s| s == GattCommunicationStatus::Success))
            .and_then(|r| r.Services().ok())
        else {
            close(&device);
            return Err("its services were not read (the connection failed)");
        };
        let want = |id: u128| GUID::from_u128(id);
        let (mut cmd, mut reply, mut input, mut vib) = (None, None, None, None);
        let mut services = Vec::new();
        for service in found {
            let Some(chars) = wait(service.GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached), 10_000)
                .filter(|r| r.Status().is_ok_and(|s| s == GattCommunicationStatus::Success))
                .and_then(|r| r.Characteristics().ok())
            else {
                let _ = service.Close();
                continue;
            };
            let mut ours = false;
            for c in chars {
                let Ok(uuid) = c.Uuid() else { continue };
                let slot = if uuid == want(proto::UUID_CMD) {
                    &mut cmd
                } else if uuid == want(proto::UUID_REPLY) {
                    &mut reply
                } else if uuid == want(proto::UUID_INPUT) {
                    &mut input
                } else if [proto::UUID_VIB_JOYCON_R, proto::UUID_VIB_JOYCON_L, proto::UUID_VIB_PRO].iter().any(|&v| uuid == want(v)) {
                    &mut vib
                } else {
                    continue;
                };
                if slot.is_none() {
                    *slot = Some(c);
                    ours = true;
                }
            }
            if ours {
                services.push(service);
            } else {
                let _ = service.Close();
            }
        }
        let (Some(cmd), Some(reply), Some(input)) = (cmd, reply, input) else {
            services.iter().for_each(|s| drop(s.Close()));
            close(&device);
            return Err("not the GATT service of a Switch 2 controller");
        };
        let mut link = WinLink {
            id,
            device,
            services,
            cmd,
            reply,
            input,
            vib,
            status_token,
            reply_token: 0,
            input_token: Cell::new(None),
            fast: None,
            events: events.clone(),
        };
        // (From here, dropping the link closes what it holds.)
        link.reply_token = link.subscribe(&link.reply, false).ok_or("no replies")?;
        link.fast = link.prefer_fast(addr);
        Ok(link)
    }

    /// Asks Windows 11 for its shortest connection interval.
    fn prefer_fast(&self, addr: u64) -> Option<BluetoothLEPreferredConnectionParametersRequest> {
        let request = BluetoothLEPreferredConnectionParameters::ThroughputOptimized().and_then(|p| self.device.RequestPreferredConnectionParameters(&p));
        match request {
            Ok(r) if r.Status().is_ok_and(|s| s.0 == 1) => Some(r),
            Ok(r) => {
                log(format_args!("Switch 2 controller {addr:012X}: throughput-optimised connection refused ({:?})", r.Status().map(|s| s.0)));
                let _ = r.Close();
                None
            }
            Err(_) => None, // Windows 10.
        }
    }

    /// Its notifications to the hub: replies, or (`input`) reports. The handler's token.
    fn subscribe(&self, c: &GattCharacteristic, input: bool) -> Option<i64> {
        let (events, link) = (self.events.clone(), self.id);
        let changed = TypedEventHandler::new(move |_: Ref<GattCharacteristic>, args: Ref<GattValueChangedEventArgs>| {
            let Some(args) = args.as_ref() else { return Ok(()) };
            let data = bytes(&args.CharacteristicValue()?);
            let _ = events.send(if input { Event::Report { link, data } } else { Event::Reply { link, data } });
            Ok(())
        });
        let token = c.ValueChanged(&changed).ok()?;
        let on = wait(c.WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::Notify), 5000);
        if on == Some(GattCommunicationStatus::Success) {
            Some(token)
        } else {
            let _ = c.RemoveValueChanged(token);
            None
        }
    }

    fn write(c: &GattCharacteristic, d: &[u8]) -> bool {
        // Without response: nothing to wait for.
        buffer(d).and_then(|b| c.WriteValueWithOptionAsync(&b, GattWriteOption::WriteWithoutResponse)).is_ok()
    }

    /// The console's 85 00 to the input's rate descriptor, before its reports are turned on.
    fn write_rate(&self) {
        let written = wait(self.input.GetDescriptorsForUuidAsync(GUID::from_u128(proto::UUID_RATE_DESCRIPTOR)), 5000)
            .and_then(|r| r.Descriptors().ok())
            .and_then(|d| d.GetAt(0).ok())
            .and_then(|d| buffer(&proto::RATE_PAYLOAD).ok().and_then(|b| wait(d.WriteValueAsync(&b), 5000)));
        if written != Some(GattCommunicationStatus::Success) {
            log(format_args!("Switch 2 controller: its report-rate descriptor was not written"));
        }
    }
}

impl Link for WinLink {
    fn write_cmd(&self, d: &[u8]) -> bool {
        Self::write(&self.cmd, d)
    }

    fn write_vib(&self, d: &[u8]) -> bool {
        self.vib.as_ref().is_some_and(|v| Self::write(v, d))
    }

    fn start_input(&self) -> bool {
        self.write_rate();
        let token = self.subscribe(&self.input, true);
        self.input_token.set(token);
        token.is_some()
    }
}

impl Drop for WinLink {
    fn drop(&mut self) {
        let _ = self.reply.RemoveValueChanged(self.reply_token);
        if let Some(token) = self.input_token.get() {
            let _ = self.input.RemoveValueChanged(token);
        }
        for service in &self.services {
            let _ = service.Close();
        }
        if let Some(fast) = self.fast.take() {
            let _ = fast.Close();
        }
        let _ = self.device.RemoveConnectionStatusChanged(self.status_token);
        let _ = self.device.Close();
    }
}
