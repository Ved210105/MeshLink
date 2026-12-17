//! Windows 11 Bluetooth Hands-Free (`HfBackend`) via WinRT `PhoneLineTransportDevice` +
//! `BluetoothDevice` pairing fallback.
//!
//! All blocking WinRT `.get()` operations execute on dedicated MTA worker threads with bounded
//! timeouts so `winit`'s STA UI event loop can never block or deadlock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use windows::core::{IInspectable, Ref, HSTRING};
use windows::ApplicationModel::Calls::{
    PhoneLineTransport, PhoneLineTransportDevice, TransportDeviceAudioRoutingStatus,
};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothDevice, BluetoothMajorClass};
use windows::Devices::Enumeration::{DeviceAccessStatus, DeviceInformation};
use windows::Foundation::TypedEventHandler;

use crate::handsfree::{GatewayInfo, HfBackend, HfLink, HfpEvent};

const BT_CLASSIC_PREFIX: &str = "btclassic:";

pub struct WinHfBackend;

fn enumerate_gateways_mta() -> Result<Vec<GatewayInfo>, String> {
    // Check whether a Bluetooth adapter exists on this PC.
    if let Ok(op) = BluetoothAdapter::GetDefaultAsync() {
        if op.get().is_err() {
            return Err("No Bluetooth adapter available on this PC".into());
        }
    }

    let mut out = Vec::new();
    // 1. Registered Windows HFP PhoneLineTransportDevices (Phone Link / HFP transport).
    if let Ok(selector) = PhoneLineTransportDevice::GetDeviceSelectorForPhoneLineTransport(
        PhoneLineTransport::Bluetooth,
    ) {
        if let Ok(list) = DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|o| o.get())
        {
            let count = list.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(info) = list.GetAt(i) {
                    let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
                    let name = info
                        .Name()
                        .map(|s| s.to_string().trim().to_string())
                        .unwrap_or_default();
                    if !id.is_empty() && !name.is_empty() {
                        out.push(GatewayInfo { name, address: id });
                    }
                }
            }
        }
    }

    // 2. Fallback: paired Classic Bluetooth phones when Phone Link hasn't registered a transport
    //    device yet, so the user still sees their paired phone and gets accurate guidance.
    if out.is_empty() {
        if let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
            if let Ok(list) =
                DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|o| o.get())
            {
                let count = list.Size().unwrap_or(0);
                for i in 0..count {
                    let Ok(info) = list.GetAt(i) else {
                        continue;
                    };
                    let Ok(raw_id) = info.Id() else {
                        continue;
                    };
                    let is_phone = BluetoothDevice::FromIdAsync(&raw_id)
                        .and_then(|o| o.get())
                        .and_then(|d| d.ClassOfDevice())
                        .and_then(|c| c.MajorClass())
                        .map(|m| m == BluetoothMajorClass::Phone)
                        .unwrap_or(false);
                    if !is_phone {
                        continue;
                    }
                    let name = info
                        .Name()
                        .map(|s| s.to_string().trim().to_string())
                        .unwrap_or_default();
                    let id = raw_id.to_string();
                    if !id.is_empty() && !name.is_empty() {
                        out.push(GatewayInfo {
                            name,
                            address: format!("{BT_CLASSIC_PREFIX}{id}"),
                        });
                    }
                }
            }
        }
    }

    Ok(out)
}

impl HfBackend for WinHfBackend {
    fn gateways(&self) -> Result<Vec<GatewayInfo>, String> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("meshlink-win-bt-enum".into())
            .spawn(move || {
                let _ = tx.send(enumerate_gateways_mta());
            })
            .map_err(|e| format!("Bluetooth worker thread: {e}"))?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "Bluetooth device query timed out".to_string())?
    }

    fn local_address(&self) -> Option<String> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("meshlink-win-bt-addr".into())
            .spawn(move || {
                let addr = BluetoothAdapter::GetDefaultAsync()
                    .and_then(|op| op.get())
                    .and_then(|a| a.BluetoothAddress())
                    .ok()
                    .filter(|a| *a != 0)
                    .map(|a| format!("{a:012X}"));
                let _ = tx.send(addr);
            })
            .ok()?;
        rx.recv_timeout(Duration::from_secs(3)).ok().flatten()
    }

    fn open(
        &self,
        address: &str,
        emit: Box<dyn Fn(HfpEvent) + Send + Sync>,
    ) -> Result<Box<dyn HfLink>, String> {
        Ok(Box::new(WinHfLink {
            device_id: address.to_string(),
            emit: Arc::from(emit),
            connected: Arc::new(AtomicBool::new(false)),
            closed: Arc::new(AtomicBool::new(false)),
            watch: Arc::new(Mutex::new(None)),
        }))
    }
}

struct WinHfLink {
    device_id: String,
    emit: Arc<dyn Fn(HfpEvent) + Send + Sync>,
    connected: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    /// Device + `AudioRoutingStatusChanged` registration token while connected, so voice-route
    /// changes made on the phone (or by Windows) are reported instead of guessed.
    watch: Arc<Mutex<Option<(PhoneLineTransportDevice, i64)>>>,
}

fn is_local_route(status: TransportDeviceAudioRoutingStatus) -> bool {
    status == TransportDeviceAudioRoutingStatus::CanRouteToLocalDevice
}

impl HfLink for WinHfLink {
    fn connect(&self) {
        let id_str = self.device_id.clone();
        let emit = Arc::clone(&self.emit);
        let connected = Arc::clone(&self.connected);
        let closed = Arc::clone(&self.closed);
        let watch = Arc::clone(&self.watch);
        let _ = std::thread::Builder::new()
            .name("meshlink-win-hfp".into())
            .spawn(move || {
                if id_str.starts_with(BT_CLASSIC_PREFIX) {
                    // Paired in Windows Bluetooth Settings, but no PhoneLineTransportDevice is
                    // registered yet (requires Windows Phone Link or MSIX capability).
                    (emit)(HfpEvent::Connected { code: 3 });
                    return;
                }
                let h_id = HSTRING::from(&id_str);
                let Ok(dev) = PhoneLineTransportDevice::FromId(&h_id) else {
                    (emit)(HfpEvent::Connected { code: -1 });
                    return;
                };
                let access = dev
                    .RequestAccessAsync()
                    .and_then(|op| op.get())
                    .unwrap_or(DeviceAccessStatus::DeniedBySystem);
                if access != DeviceAccessStatus::Allowed {
                    (emit)(HfpEvent::Connected { code: access.0 });
                    return;
                }
                if !dev.IsRegistered().unwrap_or(false) {
                    let _ = dev.RegisterApp();
                }
                match dev.ConnectAsync().and_then(|op| op.get()) {
                    Ok(true) => {
                        if closed.load(Ordering::Acquire) {
                            return;
                        }
                        connected.store(true, Ordering::Release);
                        (emit)(HfpEvent::Connected { code: 0 });
                        let route_emit = Arc::clone(&emit);
                        let route_closed = Arc::clone(&closed);
                        let handler =
                            TypedEventHandler::<PhoneLineTransportDevice, IInspectable>::new(
                                move |sender: Ref<PhoneLineTransportDevice>, _| {
                                    if route_closed.load(Ordering::Acquire) {
                                        return Ok(());
                                    }
                                    if let Ok(d) = sender.ok() {
                                        if let Ok(st) = d.AudioRoutingStatus() {
                                            (route_emit)(if is_local_route(st) {
                                                HfpEvent::AudioOpened { code: 0 }
                                            } else {
                                                HfpEvent::AudioClosed
                                            });
                                        }
                                    }
                                    Ok(())
                                },
                            );
                        if let Ok(token) = dev.AudioRoutingStatusChanged(&handler) {
                            if let Ok(mut w) = watch.lock() {
                                *w = Some((dev.clone(), token));
                            }
                        }
                        if dev
                            .AudioRoutingStatus()
                            .map(is_local_route)
                            .unwrap_or(false)
                        {
                            (emit)(HfpEvent::AudioOpened { code: 0 });
                        }
                    }
                    Ok(false) => {
                        (emit)(HfpEvent::Connected { code: 1 });
                    }
                    Err(e) => {
                        (emit)(HfpEvent::Connected { code: e.code().0 });
                    }
                }
            });
    }

    fn disconnect(&self) {
        self.closed.store(true, Ordering::Release);
        self.connected.store(false, Ordering::Release);
        if let Ok(mut w) = self.watch.lock() {
            if let Some((dev, token)) = w.take() {
                let _ = dev.RemoveAudioRoutingStatusChanged(token);
            }
        }
    }

    fn accept_call(&self) {
        self.audio_to_computer();
    }

    fn end_call(&self) {}

    fn audio_to_computer(&self) {
        if !self.connected.load(Ordering::Acquire)
            || self.closed.load(Ordering::Acquire)
            || self.device_id.starts_with(BT_CLASSIC_PREFIX)
        {
            return;
        }
        let id_str = self.device_id.clone();
        let emit = Arc::clone(&self.emit);
        let closed = Arc::clone(&self.closed);
        let _ = std::thread::Builder::new()
            .name("meshlink-win-hfp-audio".into())
            .spawn(move || {
                let h_id = HSTRING::from(&id_str);
                let Ok(dev) = PhoneLineTransportDevice::FromId(&h_id) else {
                    return;
                };
                if dev.ConnectAsync().and_then(|op| op.get()).unwrap_or(false)
                    && !closed.load(Ordering::Acquire)
                {
                    let can_route = dev
                        .AudioRoutingStatus()
                        .map(|s| s == TransportDeviceAudioRoutingStatus::CanRouteToLocalDevice)
                        .unwrap_or(false);
                    if can_route {
                        (emit)(HfpEvent::AudioOpened { code: 0 });
                    }
                }
            });
    }

    fn audio_to_phone(&self) {
        (self.emit)(HfpEvent::AudioClosed);
    }

    fn set_muted(&self, _muted: bool) {}

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
}
