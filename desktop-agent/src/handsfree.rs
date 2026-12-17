//! Cellular call audio on this computer via Bluetooth Hands-Free Profile (HFP).
//!
//! Android does not let third-party apps capture or inject cellular call audio
//! (`AudioSource.VOICE_CALL` needs `CAPTURE_AUDIO_OUTPUT`, a `signature|privileged|role`
//! permission), so MeshLink never streams call audio over the LAN. When the user takes a call
//! on this computer, the computer becomes the phone's Bluetooth hands-free unit (HF) and the
//! phone (audio gateway, AG) sends voice over SCO/eSCO to this computer's mic and speakers.
//!
//! # Design (see `docs/call-audio-hfp.md`)
//!
//! * **Intent-driven.** A link is opened only when the user answers or dials *on this
//!   computer*. Nothing connects on ring, so answering on the handset never sends audio to a
//!   computer, and several computers never fight over the phone.
//! * **Phone is the source of truth.** The phone reports `CALL_AUDIO` over the LAN: whether its
//!   classic Bluetooth is on, which addresses hold an HFP link, and which one carries voice.
//!   Compared against this computer's own adapter address, that tells us authoritatively
//!   whether audio is here, even on stacks that do not report SCO events (Windows).
//! * **Bounded.** Every connect attempt has a deadline, same-name duplicate pairings are tried
//!   in turn, SCO is re-requested with back-off, and on any dead end the phone is told to put
//!   the call on its speakerphone so the user is never left in silence.
//! * **Cooperative with the phone.** Before answering/dialing, the computer sends
//!   `CallAction::PreferBluetooth` so the phone holds off its automatic speakerphone briefly;
//!   if Bluetooth cannot deliver, the computer sends `SpeakerOn` explicitly.
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use meshlink_proto::msg::{AudioRoute, CallAction, CallAudioStatus};

/// How long one service-level connect attempt may take (a Bluetooth page timeout is ~5.1 s).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(9);
/// Back-off between SCO (voice) requests after the call is live.
const SCO_RETRY_DELAYS_MS: [u64; 3] = [700, 1600, 3200];

/// Renamed from `handsfree-voice-blocked`: those verdicts were reached without microphone access.
const VOICE_BLOCKED_FILE: &str = "handsfree-voice-blocked-v2";

/// One Bluetooth device paired with this computer that offers the HFP audio-gateway role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayInfo {
    pub name: String,
    /// Bluetooth address / device identifier as reported by the OS (persisted for user selection).
    pub address: String,
}

/// Raw events from the platform HFP stack and the bridge's own timers (delivered on the UI
/// thread via the event loop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows")),
    expect(dead_code, reason = "native adapters only run on macOS and Windows")
)]
pub enum HfpEvent {
    /// Service-level connection result; `code` is the OS status (0 = success).
    Connected {
        code: i32,
    },
    // The Windows backend has no SLC/indicator callbacks (PhoneLineTransportDevice only
    // reports audio routing), so these three are macOS-only producers.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Disconnected,
    /// Synchronous (SCO/eSCO) voice-audio link result; `code` is the OS status (0 = success).
    AudioOpened {
        code: i32,
    },
    AudioClosed,
    /// HFP `call` indicator.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CallActive(bool),
    /// HFP `callsetup` indicator (0 none, 1 incoming, 2 outgoing, 3 remote alerting).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CallSetup(u8),
    /// Connect deadline for attempt `token` passed.
    ConnectTimeout(u64),
    /// Time to re-request voice audio for attempt `token`.
    ScoRetry(u64),
}

/// User-visible state of the hands-free audio link.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HfpLink {
    /// No call, link closed.
    #[default]
    Idle,
    /// This platform has no supported hands-free backend.
    Unsupported,
    /// No paired Bluetooth gateway matches the phone; user must pair or pick one.
    NoMatch,
    /// The phone reports its Bluetooth is switched off.
    PhoneBluetoothOff,
    Connecting,
    /// Control link up; voice audio is on the phone (speakerphone or headset).
    Connected,
    /// Voice audio is routed to this computer's microphone and speakers.
    AudioHere,
    Failed,
    /// This computer's Bluetooth stack declined the phone's voice (SCO) link on a previous
    /// call, so calls are not routed here (prevents stealing audio from the phone's headset).
    VoiceBlocked,
}

impl HfpLink {
    pub fn label(&self) -> &'static str {
        match self {
            HfpLink::Idle => "Bluetooth idle",
            HfpLink::Unsupported => "Phone speakerphone",
            HfpLink::NoMatch => "Phone speakerphone (Bluetooth not paired)",
            HfpLink::PhoneBluetoothOff => "Phone Bluetooth is off",
            HfpLink::Connecting => "Connecting Bluetooth…",
            HfpLink::Connected => "Audio on phone",
            HfpLink::AudioHere => "Audio on this computer",
            HfpLink::Failed => "Phone speakerphone",
            HfpLink::VoiceBlocked => "Audio stays on phone",
        }
    }
}

/// The phone's last `CALL_AUDIO` report.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PhoneAudio {
    pub bluetooth_on: bool,
    pub hfp_connected: Vec<String>,
    pub sco_device: Option<String>,
    pub route: Option<AudioRoute>,
    pub in_call: bool,
}

impl PhoneAudio {
    pub fn from_status(s: &CallAudioStatus) -> Self {
        Self {
            bluetooth_on: s.bluetooth_on,
            hfp_connected: s
                .hfp_connected
                .iter()
                .map(|a| normalize_address(a.as_str()))
                .collect(),
            sco_device: s.sco_device.as_ref().map(|a| normalize_address(a.as_str())),
            route: Some(s.route),
            in_call: s.in_call,
        }
    }
}

/// Hands-free status rendered by the Calls UI (lives in `AppState`).
#[derive(Debug, Clone, Default)]
pub struct HandsFreeStatus {
    pub link: HfpLink,
    /// Bluetooth name of the gateway in use or saved.
    pub gateway_name: Option<String>,
    pub muted: bool,
    /// Actionable message for the user (why audio is not on the computer and what to do).
    pub message: Option<String>,
    /// Paired gateways offered so the user can choose their phone for Bluetooth audio.
    pub candidates: Vec<GatewayInfo>,
    /// Saved gateway address/id (if any) for pre-call display in the dialer card.
    pub saved_address: Option<String>,
    /// Latest phone-side report (`None` until the phone sends one; older phone builds never do).
    pub phone: Option<PhoneAudio>,
}

/// Calls-UI actions for the hands-free link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandsFreeAction {
    ToggleMute,
    AudioToComputer,
    AudioToPhone,
    /// Remember this gateway (by address) for call audio; if a call is active, connect it now.
    UseGateway(String),
    /// Refresh the list of paired Bluetooth HFP gateways for pre-call selection.
    RefreshGateways,
    Retry,
    /// Ask the phone to prompt the user to turn its Bluetooth on.
    RequestPhoneBluetooth,
}

/// One open hands-free link to a gateway.
pub trait HfLink {
    fn connect(&self);
    fn disconnect(&self);
    fn accept_call(&self);
    fn end_call(&self);
    fn audio_to_computer(&self);
    fn audio_to_phone(&self);
    fn set_muted(&self, muted: bool);
    fn is_connected(&self) -> bool;
}

/// Platform hands-free stack.
pub trait HfBackend {
    /// Paired devices offering the HFP audio-gateway role.
    fn gateways(&self) -> Result<Vec<GatewayInfo>, String>;
    /// Create a link to `address`; events are delivered through `emit`.
    fn open(
        &self,
        address: &str,
        emit: Box<dyn Fn(HfpEvent) + Send + Sync>,
    ) -> Result<Box<dyn HfLink>, String>;
    /// This computer's own Bluetooth adapter address (`AA:BB:CC:DD:EE:FF`), if known.
    fn local_address(&self) -> Option<String> {
        None
    }
    /// Whether the OS lets this app use the microphone. Shows the OS prompt (without waiting for
    /// it) if the user was never asked. A refused voice link proves nothing until this is true.
    fn microphone_ready(&self) -> bool {
        true
    }
}

/// Bridges phone-reported call state (LAN) with the local hands-free link.
pub struct HandsFreeBridge {
    backend: Option<Box<dyn HfBackend>>,
    emit: Arc<dyn Fn(HfpEvent) + Send + Sync>,
    saved_path: Option<PathBuf>,
    link: Option<Box<dyn HfLink>>,
    phone_name: String,
    local_address: Option<String>,
    /// The user answered or dialed on this computer, so voice audio belongs here.
    want_audio_here: bool,
    accept_on_connect: bool,
    /// True once the phone reported `CALL_STATE(OffHook)` over LAN for our call.
    lan_offhook: bool,
    call_active: bool,
    call_setup: u8,
    audio_here: bool,
    /// Remaining same-name gateway addresses to try if the current attempt fails.
    pending_gateways: Vec<GatewayInfo>,
    /// Increments per connect attempt; stale timer events carry an old token.
    attempt: u64,
    sco_tries: usize,
    /// Phone commands the event loop must send (drained with [`Self::take_phone_commands`]).
    phone_commands: Vec<CallAction>,
    /// Speaker fallback already requested for the current call.
    fallback_sent: bool,
    /// Marker file: this computer's Bluetooth stack refused the voice link (see
    /// [`HfpLink::VoiceBlocked`]). Cleared by Retry / "Use Computer" or a successful voice link.
    blocked_path: Option<PathBuf>,
}

impl HandsFreeBridge {
    /// Bridge using this platform's backend (`None` → [`HfpLink::Unsupported`]).
    pub fn new(emit: Box<dyn Fn(HfpEvent) + Send + Sync>) -> Self {
        let dir = crate::autostart::app_data_dir();
        let saved_path = dir.as_ref().map(|d| d.join("handsfree-gateway"));
        let mut b = Self::with_backend(platform_backend(), emit, saved_path);
        b.blocked_path = dir.map(|d| d.join(VOICE_BLOCKED_FILE));
        b
    }

    pub fn with_backend(
        backend: Option<Box<dyn HfBackend>>,
        emit: Box<dyn Fn(HfpEvent) + Send + Sync>,
        saved_path: Option<PathBuf>,
    ) -> Self {
        let local_address = backend
            .as_ref()
            .and_then(|b| b.local_address())
            .map(|a| normalize_address(&a));
        Self {
            backend,
            emit: Arc::from(emit),
            saved_path,
            link: None,
            phone_name: String::new(),
            local_address,
            want_audio_here: false,
            accept_on_connect: false,
            lan_offhook: false,
            call_active: false,
            call_setup: 0,
            audio_here: false,
            pending_gateways: Vec::new(),
            attempt: 0,
            sco_tries: 0,
            phone_commands: Vec::new(),
            fallback_sent: false,
            blocked_path: None,
        }
    }

    /// True once this computer's Bluetooth stack has refused the voice link (persisted).
    pub fn voice_blocked(&self) -> bool {
        self.blocked_path.as_ref().is_some_and(|p| p.exists())
    }

    fn set_voice_blocked(&mut self, blocked: bool) {
        let Some(p) = &self.blocked_path else { return };
        if blocked {
            crate::diag::log("hfp", "voice link refused by this computer; remembering");
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, b"1");
        } else if p.exists() {
            crate::diag::log("hfp", "voice-blocked marker cleared");
            let _ = std::fs::remove_file(p);
        }
    }

    /// Commands for the phone produced by the last bridge call (`PreferBluetooth`, `SpeakerOn`,
    /// `BluetoothOn`). The event loop sends them as `CALL_CMD`.
    pub fn take_phone_commands(&mut self) -> Vec<CallAction> {
        std::mem::take(&mut self.phone_commands)
    }

    /// Whether answering/dialing here will try Bluetooth audio (so the phone should wait).
    pub fn will_try_bluetooth(&self, st: &HandsFreeStatus) -> bool {
        self.backend.is_some()
            && !self.voice_blocked()
            && !matches!(st.phone.as_ref(), Some(p) if !p.bluetooth_on)
    }

    /// Populate paired Bluetooth gateways and any saved gateway name for the dialer card.
    pub fn sync_candidates(&mut self, phone_name: &str, st: &mut HandsFreeStatus) {
        if !phone_name.is_empty() {
            self.phone_name = phone_name.to_string();
        }
        let saved = self.saved_address();
        st.saved_address = saved.clone();
        if self.voice_blocked() && self.link.is_none() && st.link == HfpLink::Idle {
            st.link = HfpLink::VoiceBlocked;
            st.message = Some(voice_blocked_message().into());
        }
        let Some(backend) = &self.backend else {
            return;
        };
        if let Ok(gws) = backend.gateways() {
            if let Some(&idx) = pick_gateways(saved.as_deref(), &self.phone_name, &gws).first() {
                st.gateway_name = Some(gws[idx].name.clone());
            }
            st.candidates = dedup_by_address(gws);
        }
    }

    /// Phone reported an incoming call. Intentionally does **not** touch Bluetooth: connecting a
    /// hands-free unit now would make the phone send the call to this computer even if the user
    /// answers on the handset (and several computers would race for the phone).
    pub fn on_ringing(&mut self, phone_name: &str, st: &mut HandsFreeStatus) {
        crate::diag::log("hfp", "on_ringing (no pre-connect)");
        if !phone_name.is_empty() {
            self.phone_name = phone_name.to_string();
        }
        self.want_audio_here = false;
        self.lan_offhook = false;
        self.call_setup = 1;
        self.fallback_sent = false;
        st.message = None;
        if self.link.is_none() {
            st.link = HfpLink::Idle;
        }
    }

    /// The user pressed Answer on this computer (the LAN `Answer` command is sent separately).
    pub fn on_answer_here(&mut self, st: &mut HandsFreeStatus) {
        crate::diag::log(
            "hfp",
            &format!("on_answer_here link={}", self.link.is_some()),
        );
        self.want_audio_here = true;
        self.fallback_sent = false;
        match &self.link {
            Some(l) if l.is_connected() => l.accept_call(),
            Some(_) => self.accept_on_connect = true,
            None => {
                self.accept_on_connect = true;
                let name = self.phone_name.clone();
                self.start(&name, st);
            }
        }
    }

    /// The user placed a call from this computer.
    pub fn on_dial_here(&mut self, phone_name: &str, st: &mut HandsFreeStatus) {
        crate::diag::log("hfp", "on_dial_here");
        self.want_audio_here = true;
        self.lan_offhook = false;
        self.call_setup = 2;
        self.fallback_sent = false;
        self.start(phone_name, st);
    }

    /// Phone reported the call is off-hook (answered or dialing).
    pub fn on_offhook(&mut self, answered_here: bool, st: &mut HandsFreeStatus) {
        crate::diag::log(
            "hfp",
            &format!(
                "on_offhook answered_here={answered_here} want={}",
                self.want_audio_here
            ),
        );
        if !(answered_here || self.want_audio_here) {
            // Answered on the handset or another device: keep audio there.
            if let Some(l) = &self.link {
                l.audio_to_phone();
            }
            self.close(st);
            return;
        }
        self.want_audio_here = true;
        self.lan_offhook = true;
        self.request_audio_here();
    }

    /// The user pressed End on this computer (the LAN `HangUp` command is sent separately).
    pub fn on_hang_up(&mut self) {
        if let Some(l) = &self.link {
            if l.is_connected() {
                l.end_call();
            }
        }
    }

    /// Phone reported the call is over (idle / missed) or the card was dismissed. The link is
    /// closed so later calls answered on the handset stay on the handset.
    pub fn on_call_ended(&mut self, st: &mut HandsFreeStatus) {
        crate::diag::log("hfp", "on_call_ended");
        self.close(st);
        st.message = if st.link == HfpLink::VoiceBlocked {
            Some(voice_blocked_message().into())
        } else {
            None
        };
    }

    /// The phone's Bluetooth / call-audio report (`CALL_AUDIO`).
    pub fn on_phone_audio(&mut self, status: &CallAudioStatus, st: &mut HandsFreeStatus) {
        let pa = PhoneAudio::from_status(status);
        let sco_here = self.is_local(pa.sco_device.as_deref());
        let hfp_here = pa.hfp_connected.iter().any(|a| self.is_local(Some(a)));
        crate::diag::log(
            "hfp",
            &format!(
                "phone audio bt_on={} hfp={} hfp_here={hfp_here} sco_here={sco_here} route={:?} in_call={}",
                pa.bluetooth_on,
                pa.hfp_connected.len(),
                pa.route,
                pa.in_call
            ),
        );
        let bt_on = pa.bluetooth_on;
        let in_call = pa.in_call;
        st.phone = Some(pa);

        if !bt_on {
            if self.want_audio_here {
                self.abort_to_speaker(
                    st,
                    HfpLink::PhoneBluetoothOff,
                    "Bluetooth is off on your phone, so the call is on its speakerphone. Turn \
                     Bluetooth on to talk through this computer.",
                );
            } else if self.link.is_none() {
                st.link = HfpLink::PhoneBluetoothOff;
            }
            return;
        }
        if self.link.is_none() {
            if st.link == HfpLink::PhoneBluetoothOff {
                st.link = HfpLink::Idle;
                st.message = None;
            }
            return;
        }
        // The phone's view is used to detect voice *leaving* this computer. Voice *arriving* is
        // only trusted from the local stack's own callback: a phone reports SCO "connected" while
        // it is still asking, even when this computer then declines (seen on macOS 27).
        if !sco_here && self.audio_here && in_call {
            // Voice left this computer without us asking (the phone or another headset took
            // it): ask again within the retry budget, then give up cleanly.
            self.audio_here = false;
            st.link = HfpLink::Connected;
            if self.want_audio_here {
                self.schedule_sco_retry(st);
            }
        } else if hfp_here && st.link == HfpLink::Connecting {
            st.link = HfpLink::Connected;
        }
    }

    pub fn handle_action(&mut self, action: HandsFreeAction, st: &mut HandsFreeStatus) {
        crate::diag::log("hfp", &format!("action {action:?}"));
        match action {
            HandsFreeAction::ToggleMute => {
                if let Some(l) = &self.link {
                    st.muted = !st.muted;
                    l.set_muted(st.muted);
                }
            }
            HandsFreeAction::AudioToComputer => {
                self.set_voice_blocked(false);
                self.want_audio_here = true;
                self.fallback_sent = false;
                match &self.link {
                    Some(l) if l.is_connected() => {
                        self.sco_tries = 0;
                        l.audio_to_computer();
                    }
                    Some(_) => {}
                    None => {
                        self.phone_commands.push(CallAction::PreferBluetooth);
                        let name = self.phone_name.clone();
                        self.start(&name, st);
                    }
                }
            }
            HandsFreeAction::AudioToPhone => {
                self.want_audio_here = false;
                if let Some(l) = &self.link {
                    l.audio_to_phone();
                }
            }
            HandsFreeAction::UseGateway(address) => {
                self.set_voice_blocked(false);
                if let Some(p) = &self.saved_path {
                    if let Some(dir) = p.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(p, address.as_bytes());
                }
                st.saved_address = Some(address);
                let in_call = self.want_audio_here || self.lan_offhook;
                let offhook = self.lan_offhook;
                self.close(st);
                let name = self.phone_name.clone();
                if in_call {
                    self.want_audio_here = true;
                    self.lan_offhook = offhook;
                    self.start(&name, st);
                } else {
                    self.sync_candidates(&name, st);
                }
            }
            HandsFreeAction::RefreshGateways => {
                if let Some(b) = &self.backend {
                    b.microphone_ready();
                }
                let name = self.phone_name.clone();
                self.sync_candidates(&name, st);
            }
            HandsFreeAction::Retry => {
                self.set_voice_blocked(false);
                if !(self.want_audio_here || self.lan_offhook) && self.link.is_none() {
                    // No call: just re-enable Bluetooth for the next one.
                    st.link = HfpLink::Idle;
                    st.message = None;
                    return;
                }
                let offhook = self.lan_offhook;
                self.close(st);
                self.want_audio_here = true;
                self.lan_offhook = offhook;
                self.fallback_sent = false;
                self.phone_commands.push(CallAction::PreferBluetooth);
                let name = self.phone_name.clone();
                self.start(&name, st);
            }
            HandsFreeAction::RequestPhoneBluetooth => {
                self.phone_commands.push(CallAction::BluetoothOn);
                st.message = Some(
                    "Asked your phone to turn Bluetooth on — confirm the prompt on the phone."
                        .into(),
                );
            }
        }
    }

    pub fn handle_event(&mut self, ev: HfpEvent, st: &mut HandsFreeStatus) {
        crate::diag::log(
            "hfp",
            &format!(
                "event {ev:?} link={} want={} offhook={} active={} setup={} audio={} attempt={}",
                self.link.is_some(),
                self.want_audio_here,
                self.lan_offhook,
                self.call_active,
                self.call_setup,
                self.audio_here,
                self.attempt
            ),
        );
        match ev {
            HfpEvent::ConnectTimeout(token) => {
                if token == self.attempt
                    && self.link.as_ref().is_some_and(|l| !l.is_connected())
                    && st.link == HfpLink::Connecting
                {
                    if let Some(l) = self.link.take() {
                        l.disconnect();
                    }
                    self.try_next_or_fail(
                        st,
                        "Your phone didn't answer over Bluetooth. Is it nearby with Bluetooth on?",
                    );
                }
                return;
            }
            HfpEvent::ScoRetry(token) => {
                if token == self.attempt && self.want_audio_here && !self.audio_here {
                    self.request_audio_here();
                }
                return;
            }
            _ => {}
        }
        if self.link.is_none() {
            return; // Late event from a link we already closed.
        }
        match ev {
            HfpEvent::Connected { code: 0 } => {
                st.link = HfpLink::Connected;
                st.message = None;
                self.pending_gateways.clear();
                if self.accept_on_connect {
                    self.accept_on_connect = false;
                    if let Some(l) = &self.link {
                        l.accept_call();
                    }
                }
                if self.want_audio_here {
                    self.sco_tries = 0;
                    self.request_audio_here();
                }
            }
            HfpEvent::Connected { code } => {
                self.link = None;
                self.try_next_or_fail(
                    st,
                    &format!("Bluetooth connection to your phone failed (status {code:#x})."),
                );
            }
            HfpEvent::Disconnected => {
                let was_in_call = (self.call_active || self.lan_offhook) && self.want_audio_here;
                self.link = None;
                self.audio_here = false;
                if was_in_call {
                    self.abort_to_speaker(
                        st,
                        HfpLink::Failed,
                        "The Bluetooth link dropped, so the call moved to your phone's \
                         speakerphone. Use Retry to bring it back.",
                    );
                } else {
                    st.link = HfpLink::Idle;
                }
            }
            HfpEvent::AudioOpened { code: 0 } => {
                self.set_voice_blocked(false);
                self.audio_here = true;
                st.link = HfpLink::AudioHere;
                st.message = None;
                if st.muted {
                    if let Some(l) = &self.link {
                        l.set_muted(true);
                    }
                }
            }
            HfpEvent::AudioOpened { .. } => {
                self.audio_here = false;
                // Gateways often refuse SCO until the carrier opens the voice channel; the
                // retry schedule (and CallActive) asks again.
                self.schedule_sco_retry(st);
            }
            HfpEvent::AudioClosed => {
                self.audio_here = false;
                if st.link == HfpLink::AudioHere {
                    st.link = HfpLink::Connected;
                }
            }
            HfpEvent::CallActive(active) => {
                self.call_active = active;
                if active && self.want_audio_here && !self.audio_here {
                    self.sco_tries = 0;
                    self.request_audio_here();
                }
            }
            HfpEvent::CallSetup(mode) => {
                self.call_setup = mode;
                if mode >= 2 && self.want_audio_here && !self.audio_here {
                    self.request_audio_here();
                }
            }
            HfpEvent::ConnectTimeout(_) | HfpEvent::ScoRetry(_) => {}
        }
    }

    // ---- internals -----------------------------------------------------------------------

    fn saved_address(&self) -> Option<String> {
        self.saved_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn is_local(&self, addr: Option<&str>) -> bool {
        match (addr, &self.local_address) {
            (Some(a), Some(l)) => normalize_address(a) == *l,
            _ => false,
        }
    }

    /// Ask for voice audio on this computer if the link is up and the call needs it.
    fn request_audio_here(&mut self) {
        if self.audio_here {
            return;
        }
        if let Some(l) = &self.link {
            if l.is_connected() {
                l.audio_to_computer();
            }
        }
    }

    fn schedule_sco_retry(&mut self, st: &mut HandsFreeStatus) {
        if !self.want_audio_here || self.audio_here {
            return;
        }
        if let Some(&ms) = SCO_RETRY_DELAYS_MS.get(self.sco_tries) {
            self.sco_tries += 1;
            self.after(Duration::from_millis(ms), HfpEvent::ScoRetry(self.attempt));
        } else if self.lan_offhook || self.call_active {
            // The control link works but voice never arrived: on macOS this is the host stack
            // declining the phone's SCO request. Remember it so later calls don't pull audio
            // away from the phone, and drop the link so the phone re-routes (headset/handset).
            let mic = self.backend.as_ref().is_none_or(|b| b.microphone_ready());
            if mic {
                self.set_voice_blocked(true);
            }
            if let Some(l) = self.link.take() {
                l.disconnect();
            }
            self.audio_here = false;
            if mic {
                self.give_up(st, HfpLink::VoiceBlocked, voice_blocked_message());
            } else {
                self.give_up(st, HfpLink::Failed, microphone_message());
            }
        }
    }

    fn after(&self, delay: Duration, ev: HfpEvent) {
        let emit = Arc::clone(&self.emit);
        let _ = std::thread::Builder::new()
            .name("meshlink-hfp-timer".into())
            .spawn(move || {
                std::thread::sleep(delay);
                emit(ev);
            });
    }

    /// Give up on Bluetooth for this call: tell the phone to use its speakerphone.
    fn abort_to_speaker(&mut self, st: &mut HandsFreeStatus, link: HfpLink, msg: &str) {
        self.give_up(st, link, msg);
    }

    /// Give up on carrying voice here. If the phone has another hands-free device (e.g. the
    /// user's headset) the call is left on it; otherwise the phone switches to speakerphone.
    fn give_up(&mut self, st: &mut HandsFreeStatus, link: HfpLink, msg: &str) {
        let headset = self.phone_has_other_headset(st);
        crate::diag::log(
            "hfp",
            &format!("giving up on audio here ({link:?}) headset_on_phone={headset}"),
        );
        if !self.fallback_sent && (self.want_audio_here || self.lan_offhook) {
            self.fallback_sent = true;
            if !headset {
                self.phone_commands.push(CallAction::SpeakerOn);
            }
        }
        st.link = link;
        st.message = Some(if headset {
            format!("{msg} The call stays on the Bluetooth headset connected to your phone.")
        } else {
            msg.to_string()
        });
    }

    /// The phone reports a connected hands-free device other than this computer.
    fn phone_has_other_headset(&self, st: &HandsFreeStatus) -> bool {
        st.phone.as_ref().is_some_and(|p| {
            p.bluetooth_on && p.hfp_connected.iter().any(|a| !self.is_local(Some(a)))
        })
    }

    fn try_next_or_fail(&mut self, st: &mut HandsFreeStatus, why: &str) {
        if !self.pending_gateways.is_empty() {
            let next = self.pending_gateways.remove(0);
            crate::diag::log("hfp", "trying next paired entry for the phone");
            self.open_gateway(next, st);
            return;
        }
        self.accept_on_connect = false;
        let msg = format!("{why} The call stays on your phone's speakerphone — Retry anytime.");
        self.abort_to_speaker(st, HfpLink::Failed, &msg);
    }

    fn start(&mut self, phone_name: &str, st: &mut HandsFreeStatus) {
        if !phone_name.is_empty() {
            self.phone_name = phone_name.to_string();
        }
        if self.link.is_some() {
            return;
        }
        if matches!(st.phone.as_ref(), Some(p) if !p.bluetooth_on) {
            self.abort_to_speaker(
                st,
                HfpLink::PhoneBluetoothOff,
                "Bluetooth is off on your phone, so the call uses its speakerphone. Turn \
                 Bluetooth on to talk through this computer.",
            );
            return;
        }
        let Some(backend) = &self.backend else {
            st.link = HfpLink::Unsupported;
            st.message = Some(unsupported_message().into());
            self.fallback_sent = true; // the phone already defaults to speakerphone
            return;
        };
        if self.voice_blocked() {
            crate::diag::log("hfp", "voice blocked on this computer; not connecting");
            self.give_up(st, HfpLink::VoiceBlocked, voice_blocked_message());
            return;
        }
        let gateways = match backend.gateways() {
            Ok(g) => g,
            Err(e) => {
                self.abort_to_speaker(
                    st,
                    HfpLink::Failed,
                    &format!(
                        "Bluetooth unavailable on this computer ({e}); using your phone's \
                         speakerphone."
                    ),
                );
                return;
            }
        };
        let saved = self.saved_address();
        st.saved_address = saved.clone();
        let order = pick_gateways(saved.as_deref(), &self.phone_name, &gateways);
        st.candidates = dedup_by_address(gateways.clone());
        if order.is_empty() {
            crate::diag::log(
                "hfp",
                &format!("no matching gateway among {}", gateways.len()),
            );
            st.gateway_name = None;
            let msg = format!(
                "Pair “{}” with this computer in Bluetooth settings to talk through it{}. The \
                 call uses your phone's speakerphone for now.",
                self.phone_name,
                if gateways.is_empty() {
                    ""
                } else {
                    ", or pick your phone below"
                }
            );
            self.abort_to_speaker(st, HfpLink::NoMatch, &msg);
            return;
        }
        let mut queue: Vec<GatewayInfo> = order.into_iter().map(|i| gateways[i].clone()).collect();
        let first = queue.remove(0);
        self.pending_gateways = queue;
        self.open_gateway(first, st);
    }

    fn open_gateway(&mut self, gw: GatewayInfo, st: &mut HandsFreeStatus) {
        let Some(backend) = &self.backend else {
            return;
        };
        crate::diag::log(
            "hfp",
            &format!(
                "opening gateway ({} more to try)",
                self.pending_gateways.len()
            ),
        );
        let emit = Arc::clone(&self.emit);
        match backend.open(&gw.address, Box::new(move |ev| emit(ev))) {
            Ok(link) => {
                self.attempt = self.attempt.wrapping_add(1);
                self.call_active = false;
                self.audio_here = false;
                self.sco_tries = 0;
                st.link = HfpLink::Connecting;
                st.gateway_name = Some(gw.name);
                st.message = None;
                link.connect();
                self.link = Some(link);
                self.after(CONNECT_TIMEOUT, HfpEvent::ConnectTimeout(self.attempt));
            }
            Err(e) => {
                self.try_next_or_fail(st, &format!("Bluetooth hands-free unavailable ({e})."))
            }
        }
    }

    fn close(&mut self, st: &mut HandsFreeStatus) {
        if let Some(l) = self.link.take() {
            l.disconnect();
        }
        self.attempt = self.attempt.wrapping_add(1);
        self.want_audio_here = false;
        self.accept_on_connect = false;
        self.lan_offhook = false;
        self.call_active = false;
        self.call_setup = 0;
        self.audio_here = false;
        self.pending_gateways.clear();
        self.sco_tries = 0;
        st.link = if matches!(st.phone.as_ref(), Some(p) if !p.bluetooth_on) {
            HfpLink::PhoneBluetoothOff
        } else if self.voice_blocked() {
            HfpLink::VoiceBlocked
        } else {
            HfpLink::Idle
        };
        st.muted = false;
    }
}

fn voice_blocked_message() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS declined your phone's Bluetooth call-audio link, so calls stay on your phone \
         (speakerphone, or your headset if one is connected). Use “Try Bluetooth Again” after \
         a macOS update or re-pairing."
    } else {
        "This computer's Bluetooth declined your phone's call-audio link, so calls stay on your \
         phone (speakerphone, or your headset if one is connected). Use “Try Bluetooth Again” \
         to retry."
    }
}

fn microphone_message() -> &'static str {
    "MeshLink needs permission to use this computer's microphone. Allow it in Privacy settings, \
     then call again. This call stays on your phone's speaker."
}

fn unsupported_message() -> &'static str {
    "This computer can't carry call audio over Bluetooth; the call uses your phone's \
     speakerphone (use Speaker & Mute above)."
}

/// `fc-b2-14-96-ac-17`, `FCB214...`, `fc:b2:...` → `FC:B2:14:96:AC:17`.
pub fn normalize_address(s: &str) -> String {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() == 12 {
        hex.as_bytes()
            .chunks(2)
            .map(|p| String::from_utf8_lossy(p).to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join(":")
    } else {
        s.trim().to_ascii_uppercase()
    }
}

fn normalize_name(s: &str) -> String {
    s.replace(['\u{2019}', '\u{2018}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn looks_like_tablet(norm: &str) -> bool {
    norm.contains("ipad")
        || norm.contains("tablet")
        || norm
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "tab")
}

fn dedup_by_address(gws: Vec<GatewayInfo>) -> Vec<GatewayInfo> {
    let mut out: Vec<GatewayInfo> = Vec::new();
    for g in gws {
        if !out
            .iter()
            .any(|o| o.address.eq_ignore_ascii_case(&g.address))
        {
            out.push(g);
        }
    }
    out
}

/// Ordered gateways to try for the phone:
/// 1. The user's saved Bluetooth address/id.
/// 2. Every exact (normalized) Bluetooth-name match — macOS/Windows sometimes list the same
///    phone twice under one name, so all of them are candidates, tried in turn.
/// 3. An unambiguous substring match against non-tablet gateways (never guesses if 0 or 2+
///    match, and never matches a tablet advertising HFP AG).
pub fn pick_gateways(saved: Option<&str>, phone_name: &str, gws: &[GatewayInfo]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    if let Some(addr) = saved.map(str::trim).filter(|a| !a.is_empty()) {
        if let Some(i) = gws
            .iter()
            .position(|g| g.address.eq_ignore_ascii_case(addr))
        {
            out.push(i);
        }
    }
    let want = normalize_name(phone_name);
    if want.is_empty() {
        return out;
    }
    for (i, g) in gws.iter().enumerate() {
        let dup = out
            .iter()
            .any(|&j| gws[j].address.eq_ignore_ascii_case(&g.address));
        if normalize_name(&g.name) == want && !dup {
            out.push(i);
        }
    }
    if out.is_empty() && want.len() >= 3 && !looks_like_tablet(&want) {
        let matches: Vec<usize> = gws
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let gn = normalize_name(&g.name);
                (gn.len() >= 3
                    && !looks_like_tablet(&gn)
                    && (gn.contains(&want) || want.contains(&gn)))
                .then_some(i)
            })
            .collect();
        if matches.len() == 1 {
            out.push(matches[0]);
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn platform_backend() -> Option<Box<dyn HfBackend>> {
    Some(Box::new(crate::platform::macos::handsfree::MacHfBackend))
}

#[cfg(target_os = "windows")]
fn platform_backend() -> Option<Box<dyn HfBackend>> {
    Some(Box::new(crate::platform::windows::handsfree::WinHfBackend))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_backend() -> Option<Box<dyn HfBackend>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshlink_proto::{BStr, BVec};
    use std::cell::RefCell;
    use std::rc::Rc;

    type Log = Rc<RefCell<Vec<String>>>;

    struct FakeLink {
        log: Log,
        addr: String,
        connected: Rc<RefCell<bool>>,
    }

    impl HfLink for FakeLink {
        fn connect(&self) {
            self.log.borrow_mut().push(format!("connect {}", self.addr));
        }
        fn disconnect(&self) {
            self.log.borrow_mut().push("disconnect".into());
        }
        fn accept_call(&self) {
            self.log.borrow_mut().push("accept".into());
        }
        fn end_call(&self) {
            self.log.borrow_mut().push("end".into());
        }
        fn audio_to_computer(&self) {
            self.log.borrow_mut().push("to_computer".into());
        }
        fn audio_to_phone(&self) {
            self.log.borrow_mut().push("to_phone".into());
        }
        fn set_muted(&self, m: bool) {
            self.log
                .borrow_mut()
                .push(if m { "mute" } else { "unmute" }.into());
        }
        fn is_connected(&self) -> bool {
            *self.connected.borrow()
        }
    }

    struct FakeBackend {
        gws: Vec<GatewayInfo>,
        log: Log,
        connected: Rc<RefCell<bool>>,
        mic: bool,
    }

    impl HfBackend for FakeBackend {
        fn microphone_ready(&self) -> bool {
            self.mic
        }
        fn gateways(&self) -> Result<Vec<GatewayInfo>, String> {
            Ok(self.gws.clone())
        }
        fn open(
            &self,
            a: &str,
            _e: Box<dyn Fn(HfpEvent) + Send + Sync>,
        ) -> Result<Box<dyn HfLink>, String> {
            Ok(Box::new(FakeLink {
                log: self.log.clone(),
                addr: a.to_string(),
                connected: self.connected.clone(),
            }))
        }
        fn local_address(&self) -> Option<String> {
            Some("fc-b2-14-96-ac-17".into())
        }
    }

    fn gw(name: &str, addr: &str) -> GatewayInfo {
        GatewayInfo {
            name: name.into(),
            address: addr.into(),
        }
    }

    fn bridge(gws: Vec<GatewayInfo>) -> (HandsFreeBridge, Log, Rc<RefCell<bool>>) {
        let log: Log = Rc::default();
        let connected = Rc::new(RefCell::new(false));
        let be = FakeBackend {
            gws,
            log: log.clone(),
            connected: connected.clone(),
            mic: true,
        };
        (
            HandsFreeBridge::with_backend(Some(Box::new(be)), Box::new(|_| {}), None),
            log,
            connected,
        )
    }

    fn status(bt: bool, hfp: &[&str], sco: Option<&str>, in_call: bool) -> CallAudioStatus {
        CallAudioStatus {
            bluetooth_on: bt,
            hfp_connected: BVec::new(hfp.iter().map(|a| BStr::truncated(a)).collect()).unwrap(),
            sco_device: sco.map(BStr::truncated),
            route: if sco.is_some() {
                AudioRoute::Bluetooth
            } else {
                AudioRoute::Speaker
            },
            in_call,
        }
    }

    #[test]
    fn address_normalization() {
        assert_eq!(normalize_address("fc-b2-14-96-ac-17"), "FC:B2:14:96:AC:17");
        assert_eq!(normalize_address("FCB21496AC17"), "FC:B2:14:96:AC:17");
        assert_eq!(normalize_address("weird-id"), "WEIRD-ID");
    }

    #[test]
    fn picks_saved_then_all_exact_duplicates_never_guesses() {
        let gws = [
            gw("Ved’s Tab S9 +", "aa"),
            gw("Ved's S23 Ultra", "bb"),
            gw("Ved's S23 Ultra", "cc"),
        ];
        assert_eq!(pick_gateways(None, "ved's  s23 ultra", &gws), vec![1, 2]);
        assert_eq!(
            pick_gateways(Some("CC"), "Ved's S23 Ultra", &gws),
            vec![2, 1]
        );
        assert!(pick_gateways(None, "samsung SM-S918B", &gws).is_empty());
        let two_phones = [gw("Galaxy S23", "aa"), gw("Galaxy S23 Ultra", "bb")];
        assert!(pick_gateways(None, "Ved's Galaxy S23 Ultra", &two_phones).is_empty());
        let tab_only = [gw("Tab S9", "aa")];
        assert!(pick_gateways(None, "Ved's Tab S9 FE", &tab_only).is_empty());
    }

    #[test]
    fn ringing_never_touches_bluetooth() {
        let (mut b, log, _) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_ringing("Ved's S23 Ultra", &mut st);
        assert_eq!(st.link, HfpLink::Idle);
        assert!(log.borrow().is_empty());
        // Answered on the handset: still nothing.
        b.on_offhook(false, &mut st);
        assert!(log.borrow().is_empty());
        assert!(b.take_phone_commands().is_empty());
    }

    #[test]
    fn answer_here_connects_accepts_and_routes_audio() {
        let (mut b, log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_ringing("Ved's S23 Ultra", &mut st);
        b.on_answer_here(&mut st);
        assert_eq!(st.link, HfpLink::Connecting);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.handle_event(HfpEvent::AudioOpened { code: 0 }, &mut st);
        assert_eq!(st.link, HfpLink::AudioHere);
        assert_eq!(*log.borrow(), vec!["connect bb", "accept", "to_computer"]);
        b.on_call_ended(&mut st);
        assert_eq!(log.borrow().last().map(String::as_str), Some("disconnect"));
        assert!(b.take_phone_commands().is_empty());
    }

    #[test]
    fn phone_bluetooth_off_fails_fast_to_speaker_without_paging() {
        let (mut b, log, _) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_phone_audio(&status(false, &[], None, false), &mut st);
        assert!(!b.will_try_bluetooth(&st));
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        assert_eq!(st.link, HfpLink::PhoneBluetoothOff);
        assert!(
            log.borrow().is_empty(),
            "must not page a phone whose Bluetooth is off"
        );
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        b.handle_action(HandsFreeAction::RequestPhoneBluetooth, &mut st);
        assert_eq!(b.take_phone_commands(), vec![CallAction::BluetoothOn]);
    }

    #[test]
    fn connect_timeout_tries_duplicate_entry_then_falls_back_once() {
        let (mut b, log, _) = bridge(vec![
            gw("Ved's S23 Ultra", "bb"),
            gw("Ved's S23 Ultra", "cc"),
        ]);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        let first = b.attempt;
        b.handle_event(HfpEvent::ConnectTimeout(first), &mut st);
        assert_eq!(st.link, HfpLink::Connecting);
        // A stale timer from the first attempt is ignored.
        b.handle_event(HfpEvent::ConnectTimeout(first), &mut st);
        assert_eq!(st.link, HfpLink::Connecting);
        let second = b.attempt;
        b.handle_event(HfpEvent::ConnectTimeout(second), &mut st);
        assert_eq!(st.link, HfpLink::Failed);
        assert_eq!(
            *log.borrow(),
            vec!["connect bb", "disconnect", "connect cc", "disconnect"]
        );
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        assert!(st.message.as_deref().is_some_and(|m| m.contains("Retry")));
    }

    #[test]
    fn phone_report_never_claims_audio_here_but_detects_loss() {
        let (mut b, log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        // The phone saying "SCO to you" is not proof (the host may still decline it).
        b.on_phone_audio(
            &status(
                true,
                &["FC:B2:14:96:AC:17"],
                Some("fc:b2:14:96:ac:17"),
                true,
            ),
            &mut st,
        );
        assert_eq!(st.link, HfpLink::Connected);
        // The local stack's callback is.
        b.handle_event(HfpEvent::AudioOpened { code: 0 }, &mut st);
        assert_eq!(st.link, HfpLink::AudioHere);
        // Voice moved elsewhere on the phone: detected and re-requested.
        let before = log.borrow().iter().filter(|e| *e == "to_computer").count();
        b.on_phone_audio(&status(true, &["FC:B2:14:96:AC:17"], None, true), &mut st);
        assert_eq!(st.link, HfpLink::Connected);
        let a = b.attempt;
        b.handle_event(HfpEvent::ScoRetry(a), &mut st);
        assert!(log.borrow().iter().filter(|e| *e == "to_computer").count() > before);
    }

    fn blocked_marker(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "meshlink-test-voice-blocked-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    fn exhaust_sco(b: &mut HandsFreeBridge, st: &mut HandsFreeStatus) {
        for _ in 0..SCO_RETRY_DELAYS_MS.len() {
            b.handle_event(HfpEvent::AudioOpened { code: -1 }, st);
            let a = b.attempt;
            b.handle_event(HfpEvent::ScoRetry(a), st);
        }
        b.handle_event(HfpEvent::AudioOpened { code: -1 }, st);
    }

    #[test]
    fn declined_voice_is_remembered_link_dropped_and_retry_clears_it() {
        let (mut b, log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let marker = blocked_marker("remember");
        b.blocked_path = Some(marker.clone());
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        exhaust_sco(&mut b, &mut st);
        assert_eq!(st.link, HfpLink::VoiceBlocked);
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        assert!(log.borrow().iter().any(|e| e == "disconnect"));
        assert!(b.voice_blocked());
        assert!(!b.will_try_bluetooth(&st));
        b.on_call_ended(&mut st);
        assert_eq!(st.link, HfpLink::VoiceBlocked);

        // Next call: no Bluetooth connect at all, straight to the phone.
        log.borrow_mut().clear();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        assert!(log.borrow().iter().all(|e| !e.starts_with("connect")));
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        b.on_call_ended(&mut st);

        // "Try Bluetooth Again" with no call re-enables it.
        b.handle_action(HandsFreeAction::Retry, &mut st);
        assert!(!b.voice_blocked());
        assert_eq!(st.link, HfpLink::Idle);
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn refusal_without_microphone_access_is_not_remembered() {
        let log: Log = Rc::default();
        let connected = Rc::new(RefCell::new(false));
        let be = FakeBackend {
            gws: vec![gw("Ved's S23 Ultra", "bb")],
            log,
            connected: connected.clone(),
            mic: false,
        };
        let mut b = HandsFreeBridge::with_backend(Some(Box::new(be)), Box::new(|_| {}), None);
        let marker = blocked_marker("mic");
        b.blocked_path = Some(marker.clone());
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        exhaust_sco(&mut b, &mut st);
        assert_eq!(st.link, HfpLink::Failed);
        assert!(st
            .message
            .as_deref()
            .is_some_and(|m| m.contains("microphone")));
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        assert!(!b.voice_blocked());
        assert!(b.will_try_bluetooth(&st));
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn giving_up_leaves_call_on_phones_headset_instead_of_speaker() {
        let (mut b, _log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let marker = blocked_marker("headset");
        b.blocked_path = Some(marker.clone());
        let mut st = HandsFreeStatus::default();
        b.on_phone_audio(
            &status(
                true,
                &["AA:BB:CC:DD:8F:59"],
                Some("AA:BB:CC:DD:8F:59"),
                false,
            ),
            &mut st,
        );
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        exhaust_sco(&mut b, &mut st);
        assert_eq!(st.link, HfpLink::VoiceBlocked);
        assert!(b.take_phone_commands().is_empty());
        assert!(st.message.as_deref().is_some_and(|m| m.contains("headset")));
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn sco_refusals_retry_then_fall_back_to_speaker() {
        let (mut b, log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        for _ in 0..SCO_RETRY_DELAYS_MS.len() {
            b.handle_event(HfpEvent::AudioOpened { code: -1 }, &mut st);
            let a = b.attempt;
            b.handle_event(HfpEvent::ScoRetry(a), &mut st);
        }
        assert!(b.take_phone_commands().is_empty());
        b.handle_event(HfpEvent::AudioOpened { code: -1 }, &mut st);
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
        assert!(log.borrow().iter().filter(|e| *e == "to_computer").count() >= 4);
        assert_eq!(st.link, HfpLink::VoiceBlocked);
    }

    #[test]
    fn link_drop_mid_call_moves_call_to_speaker() {
        let (mut b, _log, connected) = bridge(vec![gw("Ved's S23 Ultra", "bb")]);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        *connected.borrow_mut() = true;
        b.handle_event(HfpEvent::Connected { code: 0 }, &mut st);
        b.on_offhook(true, &mut st);
        b.handle_event(HfpEvent::Disconnected, &mut st);
        assert_eq!(st.link, HfpLink::Failed);
        assert_eq!(b.take_phone_commands(), vec![CallAction::SpeakerOn]);
    }

    #[test]
    fn no_match_and_no_backend_report_actionable_messages() {
        let (mut b, log, _) = bridge(vec![gw("Ved's Tab S9 +", "aa")]);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Ved's S23 Ultra", &mut st);
        assert_eq!(st.link, HfpLink::NoMatch);
        assert!(st.message.as_deref().is_some_and(|m| m.contains("Pair")));
        assert!(log.borrow().is_empty());

        let mut b = HandsFreeBridge::with_backend(None, Box::new(|_| {}), None);
        let mut st = HandsFreeStatus::default();
        b.on_dial_here("Phone", &mut st);
        assert_eq!(st.link, HfpLink::Unsupported);
        assert!(st.message.is_some());
    }
}
