//! macOS Bluetooth Hands-Free (HF role) via IOBluetooth's `IOBluetoothHandsFreeDevice`.
//!
//! MeshLink does not link IOBluetooth; classes are looked up at runtime and the framework is
//! loaded through `NSBundle` if it is not already present (CoreBluetooth, linked via `btleplug`,
//! normally maps it already as clean shared-cache pages, 0 KB dirty). Nothing is created until a
//! call needs it, so the idle agent pays no memory cost. All calls run on the main thread, where
//! IOBluetooth also delivers delegate callbacks (the AppKit run loop driven by winit).
//!
//! Verified on macOS 27.2.1 (Apple Silicon) from an ad-hoc-signed app bundle carrying
//! `NSBluetoothAlwaysUsageDescription`: the service-level connection to a paired Android
//! gateway succeeds and indicators arrive. Voice audio (SCO) during a real cellular call has
//! not been verified on hardware.

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{define_class, msg_send, AllocAnyThread, DeclaredClass};
use objc2_foundation::{NSArray, NSBundle, NSObject, NSString};

use crate::handsfree::{GatewayInfo, HfBackend, HfLink, HfpEvent};

const AVFOUNDATION_PATH: &str = "/System/Library/Frameworks/AVFoundation.framework";
const IOBLUETOOTH_PATH: &str = "/System/Library/Frameworks/IOBluetooth.framework";

/// `IOBluetoothHandsFreeDeviceFeatures` we advertise:
/// - `ECAndOrNRFunction` (1<<0): Mac handles echo cancellation / noise reduction
/// - `CLIPresentation` (1<<2): caller line identification
/// - `RemoteVolumeControl` (1<<4): volume sync
/// - `EnhancedCallStatus` (1<<5): `CIND` call / callsetup indicators
/// - `CodecNegotiation` (1<<7): enables wideband mSBC (16 kHz eSCO) alongside CVSD fallback
const HF_FEATURES: u32 = (1 << 0) | (1 << 2) | (1 << 4) | (1 << 5) | (1 << 7);

struct DelegateIvars {
    emit: Box<dyn Fn(HfpEvent) + Send + Sync>,
}

fn int_value(n: Option<&AnyObject>) -> i32 {
    match n {
        // SAFETY: IOBluetooth passes `NSNumber` instances for every status/indicator argument;
        // `intValue` takes no arguments and returns a C int.
        Some(n) => unsafe { msg_send![n, intValue] },
        None => -1,
    }
}

define_class!(
    // SAFETY: `HfDelegate` inherits directly from `NSObject`, holds only a boxed Rust callback,
    // and implements `IOBluetoothHandsFreeDeviceDelegate` methods with their exact Objective-C
    // signatures (object arguments, void return). IOBluetooth calls them on the main run loop.
    #[unsafe(super(NSObject))]
    #[name = "MeshLinkHandsFreeDelegate"]
    #[ivars = DelegateIvars]
    struct HfDelegate;

    impl HfDelegate {
        #[unsafe(method(handsFree:connected:))]
        fn connected(&self, _d: Option<&AnyObject>, status: Option<&AnyObject>) {
            (self.ivars().emit)(HfpEvent::Connected { code: int_value(status) });
        }

        #[unsafe(method(handsFree:disconnected:))]
        fn disconnected(&self, _d: Option<&AnyObject>, _status: Option<&AnyObject>) {
            (self.ivars().emit)(HfpEvent::Disconnected);
        }

        #[unsafe(method(handsFree:scoConnectionOpened:))]
        fn sco_opened(&self, _d: Option<&AnyObject>, status: Option<&AnyObject>) {
            (self.ivars().emit)(HfpEvent::AudioOpened { code: int_value(status) });
        }

        #[unsafe(method(handsFree:scoConnectionClosed:))]
        fn sco_closed(&self, _d: Option<&AnyObject>, _status: Option<&AnyObject>) {
            (self.ivars().emit)(HfpEvent::AudioClosed);
        }

        #[unsafe(method(handsFree:isCallActive:))]
        fn call_active(&self, _d: Option<&AnyObject>, v: Option<&AnyObject>) {
            (self.ivars().emit)(HfpEvent::CallActive(int_value(v) == 1));
        }

        #[unsafe(method(handsFree:callSetupMode:))]
        fn call_setup(&self, _d: Option<&AnyObject>, v: Option<&AnyObject>) {
            let mode = u8::try_from(int_value(v)).unwrap_or(0);
            (self.ivars().emit)(HfpEvent::CallSetup(mode));
        }
    }
);

/// Load IOBluetooth on first use. Returns the class or `None` if unavailable.
fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    class_in(name, IOBLUETOOTH_PATH)
}

fn class_in(name: &std::ffi::CStr, framework: &str) -> Option<&'static AnyClass> {
    if let Some(c) = AnyClass::get(name) {
        return Some(c);
    }
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(framework))?;
    // SAFETY: `-[NSBundle load]` takes no arguments and returns BOOL; loading a system
    // framework from its fixed path is idempotent.
    let loaded: bool = unsafe { msg_send![&bundle, load] };
    if !loaded {
        return None;
    }
    AnyClass::get(name)
}

fn ns_to_string(s: Option<Retained<NSString>>) -> String {
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// Paired devices that advertise the HFP audio-gateway role, with their `IOBluetoothDevice`.
fn paired_gateways() -> Result<Vec<(GatewayInfo, Retained<AnyObject>)>, String> {
    if let Some(hc_cls) = class(c"IOBluetoothHostController") {
        // SAFETY: `+[IOBluetoothHostController defaultController]` returns an autoreleased
        // (possibly nil) controller; `powerState` returns `BluetoothHCIPowerState` (0 = Off).
        let powered_on: bool = unsafe {
            let hc: Option<Retained<AnyObject>> = msg_send![hc_cls, defaultController];
            match hc {
                Some(c) => {
                    let state: u32 = msg_send![&*c, powerState];
                    state != 0
                }
                None => true,
            }
        };
        if !powered_on {
            return Err(
                "Bluetooth is turned off on this Mac — turn Bluetooth on for Mac mic/speaker audio"
                    .into(),
            );
        }
    }
    let cls = class(c"IOBluetoothDevice").ok_or("IOBluetooth framework unavailable")?;
    // SAFETY: `+[IOBluetoothDevice pairedDevices]` returns an autoreleased (possibly nil)
    // `NSArray<IOBluetoothDevice *>`.
    let devices: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![cls, pairedDevices] };
    let Some(devices) = devices else {
        return Err("Bluetooth is off or access was denied".into());
    };
    let mut out = Vec::new();
    for dev in devices.iter() {
        // SAFETY: `dev` is an `IOBluetoothDevice`; `isHandsFreeAudioGateway` is a BOOL getter
        // and `name` / `addressString` return autoreleased (possibly nil) `NSString`s.
        let (is_gw, name, address) = unsafe {
            let is_gw: bool = msg_send![&*dev, isHandsFreeAudioGateway];
            let name: Option<Retained<NSString>> = msg_send![&*dev, name];
            let address: Option<Retained<NSString>> = msg_send![&*dev, addressString];
            (is_gw, name, address)
        };
        if !is_gw {
            continue;
        }
        let address = ns_to_string(address);
        if address.is_empty() {
            continue;
        }
        out.push((
            GatewayInfo {
                name: ns_to_string(name).trim().to_string(),
                address,
            },
            dev,
        ));
    }
    Ok(out)
}

/// Microphone permission; asks the user if they never decided. Only called around calls.
fn microphone_authorized() -> bool {
    // Asking without the usage text makes macOS kill the process (unbundled dev builds).
    let key = NSString::from_str("NSMicrophoneUsageDescription");
    if NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&key)
        .is_none()
    {
        crate::diag::log("hfp-mac", "microphone: not running from the app bundle");
        return false;
    }
    let Some(cls) = class_in(c"AVCaptureDevice", AVFOUNDATION_PATH) else {
        return false;
    };
    let audio = NSString::from_str("soun"); // AVMediaTypeAudio
                                            // SAFETY: `+authorizationStatusForMediaType:` takes an NSString and returns NSInteger.
    let status: isize = unsafe { msg_send![cls, authorizationStatusForMediaType: &*audio] };
    crate::diag::log("hfp-mac", &format!("microphone status {status}"));
    if status == 0 {
        let done = RcBlock::new(|granted: Bool| {
            crate::diag::log(
                "hfp-mac",
                &format!("microphone granted={}", granted.as_bool()),
            );
        });
        // SAFETY: takes an NSString and an escaping `void (^)(BOOL)` block, which the system
        // copies; the usage text was checked above.
        let _: () = unsafe {
            msg_send![cls, requestAccessForMediaType: &*audio, completionHandler: &*done]
        };
    }
    status == 3 // AVAuthorizationStatusAuthorized
}

/// IOBluetooth-backed [`HfBackend`].
pub struct MacHfBackend;

impl HfBackend for MacHfBackend {
    fn gateways(&self) -> Result<Vec<GatewayInfo>, String> {
        Ok(paired_gateways()?.into_iter().map(|(g, _)| g).collect())
    }

    fn local_address(&self) -> Option<String> {
        let cls = class(c"IOBluetoothHostController")?;
        // SAFETY: `+defaultController` returns an autoreleased (possibly nil) controller and
        // `-addressAsString` an autoreleased (possibly nil) `NSString` like "fc-b2-14-96-ac-17".
        let addr: Option<Retained<NSString>> = unsafe {
            let hc: Option<Retained<AnyObject>> = msg_send![cls, defaultController];
            match hc {
                Some(c) => msg_send![&*c, addressAsString],
                None => None,
            }
        };
        addr.map(|a| a.to_string()).filter(|a| !a.is_empty())
    }

    fn microphone_ready(&self) -> bool {
        microphone_authorized()
    }

    fn open(
        &self,
        address: &str,
        emit: Box<dyn Fn(HfpEvent) + Send + Sync>,
    ) -> Result<Box<dyn HfLink>, String> {
        microphone_authorized();
        let (_, device) = paired_gateways()?
            .into_iter()
            .find(|(g, _)| g.address.eq_ignore_ascii_case(address))
            .ok_or("phone is no longer paired with this Mac")?;
        let cls = class(c"IOBluetoothHandsFreeDevice").ok_or("IOBluetooth hands-free missing")?;
        let delegate = HfDelegate::alloc().set_ivars(DelegateIvars { emit });
        // SAFETY: `init` on a direct `NSObject` subclass returns a valid initialized instance.
        let delegate: Retained<HfDelegate> = unsafe { msg_send![super(delegate), init] };
        // SAFETY: `+alloc` on the IOBluetoothHandsFreeDevice class returns an uninitialized
        // instance; `-initWithDevice:delegate:` (macOS 10.7+) consumes it and returns nil on
        // failure. The delegate is `assign`, so `MacHfLink` keeps it retained and clears it on drop.
        let hf: Option<Retained<AnyObject>> = unsafe {
            let alloc: Allocated<AnyObject> = msg_send![cls, alloc];
            msg_send![alloc, initWithDevice: &*device, delegate: &*delegate]
        };
        let hf = hf.ok_or("could not create hands-free device")?;
        // SAFETY: `supportedFeatures` (uint32_t), `inputMuted`/`outputMuted` (BOOL), and
        // `inputVolume`/`outputVolume` (float, 0.0..=1.0) are properties declared on
        // `IOBluetoothHandsFree` (macOS 10.7+).
        unsafe {
            let _: () = msg_send![&*hf, setSupportedFeatures: HF_FEATURES];
            let _: () = msg_send![&*hf, setInputMuted: false];
            let _: () = msg_send![&*hf, setOutputMuted: false];
            let _: () = msg_send![&*hf, setInputVolume: 1.0_f32];
            let _: () = msg_send![&*hf, setOutputVolume: 1.0_f32];
        }
        Ok(Box::new(MacHfLink {
            hf,
            _delegate: delegate,
        }))
    }
}

struct MacHfLink {
    hf: Retained<AnyObject>,
    _delegate: Retained<HfDelegate>,
}

impl MacHfLink {
    fn send(&self, sel: Cmd) {
        crate::diag::log("hfp-mac", &format!("cmd {}", sel.name()));
        // SAFETY: `self.hf` is a live `IOBluetoothHandsFreeDevice`; each selector below is a
        // no-argument `void` method declared in `IOBluetoothHandsFree(Device).h` (macOS 10.7+).
        unsafe {
            let hf = &*self.hf;
            match sel {
                Cmd::Connect => msg_send![hf, connect],
                Cmd::Disconnect => msg_send![hf, disconnect],
                Cmd::Accept => msg_send![hf, acceptCall],
                Cmd::End => msg_send![hf, endCall],
                Cmd::ToComputer => msg_send![hf, transferAudioToComputer],
                Cmd::ToPhone => msg_send![hf, transferAudioToPhone],
            }
        }
    }
}

impl Cmd {
    fn name(self) -> &'static str {
        match self {
            Cmd::Connect => "connect",
            Cmd::Disconnect => "disconnect",
            Cmd::Accept => "acceptCall",
            Cmd::End => "endCall",
            Cmd::ToComputer => "transferAudioToComputer",
            Cmd::ToPhone => "transferAudioToPhone",
        }
    }
}

#[derive(Clone, Copy)]
enum Cmd {
    Connect,
    Disconnect,
    Accept,
    End,
    ToComputer,
    ToPhone,
}

impl HfLink for MacHfLink {
    fn connect(&self) {
        self.send(Cmd::Connect);
    }
    fn disconnect(&self) {
        self.send(Cmd::Disconnect);
    }
    fn accept_call(&self) {
        self.send(Cmd::Accept);
    }
    fn end_call(&self) {
        self.send(Cmd::End);
    }
    fn audio_to_computer(&self) {
        self.send(Cmd::ToComputer);
    }
    fn audio_to_phone(&self) {
        self.send(Cmd::ToPhone);
    }
    fn set_muted(&self, muted: bool) {
        // SAFETY: `inputMuted` is a BOOL property setter on `IOBluetoothHandsFree`.
        unsafe {
            let _: () = msg_send![&*self.hf, setInputMuted: muted];
        }
    }
    fn is_connected(&self) -> bool {
        // SAFETY: `isConnected` is a BOOL getter on `IOBluetoothHandsFree`.
        unsafe { msg_send![&*self.hf, isConnected] }
    }
}

impl Drop for MacHfLink {
    fn drop(&mut self) {
        let nil: Option<&AnyObject> = None;
        // SAFETY: Clearing the `assign` delegate before our delegate is released prevents
        // IOBluetooth from messaging a deallocated object after this link is gone.
        unsafe {
            let _: () = msg_send![&*self.hf, setDelegate: nil];
        }
    }
}
