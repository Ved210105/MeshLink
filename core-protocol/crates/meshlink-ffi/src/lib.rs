//! UniFFI bindings for Android (`libmeshlink_ffi.so`).
//!
//! Per AGENTS.md §3.1, Kotlin never hand-parses protocol bytes: all Noise handshakes,
//! AES-256-GCM framing, zstd/WebP compression, clipboard chunking, and BLE wake HMAC/AEAD
//! live in Rust and are called through this crate.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};

use meshlink_crypto::ble::{
    decrypt_hotspot_resp, encrypt_hotspot_resp, matches_rotating_tag, rotating_tag, sign_wake_cmd,
    verify_wake_cmd, NonceCache,
};
use meshlink_crypto::IdentityKeyPair;
use meshlink_engine::session::DEFAULT_PORT;
use meshlink_engine::{
    webp_to_png, EngineCommand, EngineConfig, EngineEvent, EngineHandle, MeshEngine, PeerTable,
};
use meshlink_proto::ble::{WakeCmd, WakeOp};
use meshlink_proto::chunk::sha256;
use meshlink_proto::msg::{
    AudioRoute, CallAction, CallAudioStatus, CallCommand, CallEvent, CallLogEntry, CallLogKind,
    CallLogReq, CallLogResp, CallState, Caps, ContactEntry, ContactsReq, ContactsResp, DialCommand,
    FsEntry, FsGet, FsListReq, FsListResp, FsThumbResp, HotspotAction, HotspotInfo, HotspotMode,
    HotspotWakeCommand, ImageFormat, NotifAction, NotifActionDesc, NotifIcon, NotifPost,
    NotifRemoved, Platform, ScreenAction, ScreenControl, ScreenFrame, SmsEvent, SmsMessage,
    SmsMsgsResp, SmsSendCommand, SmsThread, SmsThreadsResp, WifiBand,
};
use meshlink_proto::pairing::PairingUri;
use meshlink_proto::{BBytes, BStr, BVec, DeviceId};
use thiserror::Error;

uniffi::setup_scaffolding!();

#[derive(Debug, Error, uniffi::Error)]
pub enum FfiError {
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("protocol error: {0}")]
    Proto(String),
    #[error("invalid argument: {0}")]
    InvalidArg(String),
    #[error("engine error: {0}")]
    Engine(String),
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPeer {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub addr: String,
    pub battery_percent: Option<u8>,
}

/// Paired peer entry persisted in the engine peer table (online or offline).
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairedPeer {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub last_addr: Option<String>,
}

/// One action button of a mirrored notification (`is_reply` = has a `RemoteInput`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiNotifAction {
    pub title: String,
    pub is_reply: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiWakeCmd {
    pub op: u8,
    pub device_id: String,
    pub unix_time: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiHotspotInfo {
    pub ssid: String,
    pub passphrase: String,
    pub go_ip: String,
    pub port: u16,
    pub expires_unix: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiContact {
    pub name: String,
    pub number: String,
    pub label: Option<String>,
}

/// One SMS conversation summary sent from the phone (`SMS_THREADS_RESP`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiSmsThread {
    pub thread_id: u64,
    pub addresses: Vec<String>,
    pub contact_name: Option<String>,
    pub snippet: String,
    pub last_unix_ms: u64,
    pub unread: u32,
}

/// One shared file or folder (`FS_LIST_RESP`). `path` is opaque to the requester.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiFsEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_unix_ms: u64,
    pub has_thumb: bool,
}

/// One SMS message sent from the phone (`SMS_MSGS_RESP`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiSmsMessage {
    pub id: u64,
    pub thread_id: u64,
    pub address: String,
    pub body: String,
    pub when_unix_ms: u64,
    pub outgoing: bool,
    pub read: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiCallLogEntry {
    pub number: String,
    pub contact_name: Option<String>,
    pub kind: String,
    pub when_unix_ms: u64,
    pub duration_s: u32,
}

/// Callback interface implemented in Kotlin (`EngineBridge.kt`) inside `:svc`.
#[uniffi::export(callback_interface)]
pub trait EngineCallback: Send + Sync {
    fn on_listening(&self, port: u16);
    fn on_peer_connected(&self, peer: FfiPeer);
    fn on_peer_disconnected(&self, device_id: String);
    fn on_paired(&self, device_id: String, name: String, platform: String, pair_key: Vec<u8>);
    fn on_peer_removed(&self, device_id: String);
    fn on_clip_text(&self, from_id: String, from_name: String, text: String);
    fn on_clip_image(
        &self,
        from_id: String,
        from_name: String,
        width: u32,
        height: u32,
        png_bytes: Vec<u8>,
    );
    fn on_call_event(
        &self,
        from_id: String,
        call_id: u32,
        state: String,
        number: Option<String>,
        contact_name: Option<String>,
    );
    fn on_call_command(
        &self,
        from_id: String,
        call_id: u32,
        action: String,
        sms_text: Option<String>,
    );
    fn on_dial_command(&self, from_id: String, number: String, sim_slot: Option<u8>);
    fn on_contacts_req(&self, from_id: String, offset: u32, limit: u16);
    fn on_contacts_resp(&self, from_id: String, offset: u32, contacts: Vec<FfiContact>, more: bool);
    fn on_call_log_req(&self, from_id: String, before_unix_ms: Option<u64>, limit: u16);
    fn on_call_log_resp(&self, from_id: String, entries: Vec<FfiCallLogEntry>, more: bool);
    fn on_sms_event(
        &self,
        from_id: String,
        thread_id: u64,
        address: String,
        body: String,
        contact_name: Option<String>,
    );
    fn on_sms_send(
        &self,
        from_id: String,
        request_id: u32,
        address: String,
        body: String,
        sim_slot: Option<u8>,
    );
    /// A paired device asks for a page of a shared folder (`""` = top level).
    fn on_fs_list_req(
        &self,
        from_id: String,
        request_id: u32,
        path: String,
        offset: u32,
        limit: u16,
    );
    /// Answer to `request_fs_list`, or a refused `request_fs_file` (`error` set).
    fn on_fs_list_resp(
        &self,
        from_id: String,
        request_id: u32,
        entries: Vec<FfiFsEntry>,
        more: bool,
        error: Option<String>,
    );
    /// A paired device asks for one shared file; answer with `send_file_fd`.
    fn on_fs_get(&self, from_id: String, request_id: u32, path: String);
    /// A paired device asks for a small PNG preview.
    fn on_fs_thumb_req(&self, from_id: String, path: String);
    /// A paired computer asks this phone for a page of SMS conversations (newest first).
    fn on_sms_threads_req(&self, from_id: String, offset: u32, limit: u16);
    /// A paired computer asks for messages of one conversation, newest first, before a time.
    fn on_sms_msgs_req(
        &self,
        from_id: String,
        thread_id: u64,
        before_unix_ms: Option<u64>,
        limit: u16,
    );
    /// Mirrored notification with full quick-action list and optional app icon hash.
    #[allow(clippy::too_many_arguments)]
    fn on_notif_post(
        &self,
        from_id: String,
        key: String,
        app_package: String,
        app_name: String,
        title: String,
        text: String,
        actions: Vec<FfiNotifAction>,
        icon_sha256: Option<Vec<u8>>,
    );
    fn on_notif_removed(&self, from_id: String, key: String);
    fn on_notif_icon(
        &self,
        from_id: String,
        app_package: String,
        sha256: Vec<u8>,
        png_bytes: Vec<u8>,
    );
    fn on_notif_action(
        &self,
        from_id: String,
        key: String,
        action_index: u8,
        reply: Option<String>,
    );
    fn on_screen_control(&self, from_id: String, action: String, width: u16, height: u16, fps: u8);
    fn on_screen_frame(
        &self,
        from_id: String,
        seq: u32,
        width: u16,
        height: u16,
        format: String,
        data: Vec<u8>,
    );
    fn on_hotspot_cmd(&self, from_id: String, start: bool, mode: String);
    fn on_hotspot_info(&self, from_id: String, info: FfiHotspotInfo);
    fn on_ring(&self, from_id: String, start: bool);
    /// A paired device started sending a file (auto-accepted).
    fn on_file_incoming(&self, from_id: String, file_id: u64, name: String, size: u64);
    /// Progress of a file transfer in either direction (~4 updates per second).
    fn on_file_progress(
        &self,
        peer_id: String,
        file_id: u64,
        name: String,
        done: u64,
        total: u64,
        incoming: bool,
    );
    /// A file arrived and was verified; `path` is inside the download folder.
    fn on_file_received(
        &self,
        from_id: String,
        file_id: u64,
        name: String,
        path: String,
        size: u64,
    );
    /// An incoming file failed (partial data kept for resume unless corrupt).
    fn on_file_failed(&self, from_id: String, file_id: u64, name: String, reason: String);
    /// A device confirmed (`ok`) or refused a file we sent.
    fn on_file_sent(
        &self,
        to_id: String,
        file_id: u64,
        name: String,
        ok: bool,
        reason: Option<String>,
    );
}

/// Long-lived Rust engine handle owned by Android's `MeshService` (`:svc` process).
#[derive(uniffi::Object)]
pub struct FfiEngine {
    handle: EngineHandle,
    identity: IdentityKeyPair,
    ble_nonces: Mutex<NonceCache>,
}

#[uniffi::export]
impl FfiEngine {
    /// Start the Rust `tokio` `current_thread` engine on a single background thread.
    #[uniffi::constructor]
    pub fn new(
        device_name: String,
        is_tablet: bool,
        identity_bytes: Option<Vec<u8>>,
        peers_bytes: Option<Vec<u8>>,
        callback: Box<dyn EngineCallback>,
    ) -> Result<Arc<Self>, FfiError> {
        let identity = match identity_bytes {
            Some(b) if b.len() == 64 => IdentityKeyPair::from_secret_bytes(&b)
                .map_err(|e| FfiError::Crypto(e.to_string()))?,
            _ => IdentityKeyPair::generate().map_err(|e| FfiError::Crypto(e.to_string()))?,
        };
        let peers = peers_bytes
            .as_deref()
            .and_then(|b| PeerTable::from_bytes(b).ok())
            .unwrap_or_default();

        let platform = if is_tablet {
            Platform::AndroidTablet
        } else {
            Platform::AndroidPhone
        };
        let mut caps_bits = Caps::CLIP_TEXT
            | Caps::CLIP_IMAGE
            | Caps::BLE_WAKE
            | Caps::FILES
            | Caps::NOTIFICATIONS
            | Caps::WEBP
            | Caps::ZSTD;
        if !is_tablet {
            caps_bits |= Caps::TELEPHONY | Caps::SMS | Caps::HOTSPOT;
        }

        let cfg = EngineConfig {
            identity: identity.clone(),
            device_name,
            platform,
            caps: Caps(caps_bits),
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), DEFAULT_PORT),
            peers,
        };

        let (engine, handle, mut events) = MeshEngine::new(cfg);

        std::thread::Builder::new()
            .name("meshlink-android-rt".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let eng_task = tokio::spawn(async move {
                        let _ = engine.run().await;
                    });
                    let ev_task = tokio::spawn(async move {
                        while let Some(ev) = events.recv().await {
                            dispatch_event(&*callback, ev);
                        }
                    });
                    let _ = tokio::join!(eng_task, ev_task);
                });
            })
            .map_err(|e| FfiError::Engine(e.to_string()))?;

        Ok(Arc::new(Self {
            handle,
            identity,
            ble_nonces: Mutex::new(NonceCache::new()),
        }))
    }

    pub fn identity_secret_bytes(&self) -> Vec<u8> {
        self.identity.to_secret_bytes().to_vec()
    }

    pub fn peers_secret_bytes(&self) -> Result<Vec<u8>, FfiError> {
        self.handle
            .paired_peers()
            .to_bytes()
            .map_err(|e| FfiError::Engine(e.to_string()))
    }

    pub fn local_device_id(&self) -> String {
        self.handle.local_device_id().to_base32()
    }

    pub fn listen_port(&self) -> u16 {
        self.handle.listen_port()
    }

    pub fn start_qr_pairing(&self, local_ips: Vec<String>) -> Result<String, FfiError> {
        let port = self.handle.listen_port();
        let addrs: Vec<SocketAddr> = local_ips
            .iter()
            .filter_map(|s| s.parse::<IpAddr>().ok())
            .map(|ip| SocketAddr::new(ip, port))
            .collect();
        let uri = self
            .handle
            .start_qr_pairing(addrs)
            .map_err(|e| FfiError::Engine(e.to_string()))?;
        Ok(uri.to_uri())
    }

    pub fn pair_with_uri(&self, uri: String) -> Result<(), FfiError> {
        let parsed = PairingUri::parse(&uri).map_err(|e| FfiError::Proto(e.to_string()))?;
        self.handle.send(EngineCommand::PairWithUri(parsed));
        Ok(())
    }

    pub fn peer_discovered(&self, device_id: String, ip: String, port: u16) {
        if let (Ok(id), Ok(addr)) = (DeviceId::from_base32(&device_id), ip.parse::<IpAddr>()) {
            self.handle.send(EngineCommand::PeerDiscovered {
                device_id: id,
                addr: SocketAddr::new(addr, port),
            });
        }
    }

    /// Broadcast a local text copy. Returns `false` if it was suppressed as an echo of a
    /// clip we just received (or an identical repeat of the last automatic capture).
    /// `explicit` = the user pushed it on purpose (tile / share), so identical repeats go out.
    pub fn send_clip_text(&self, text: String, explicit: bool) -> bool {
        if text.is_empty() {
            return false;
        }
        if explicit {
            self.handle.reset_local_guard();
        }
        let hash = sha256(text.as_bytes());
        if self.handle.should_suppress_local_clip(&hash) {
            return false;
        }
        self.handle.send(EngineCommand::SendClipText(text));
        true
    }

    /// Broadcast a local image copy (PNG, JPEG or WebP bytes; the format is sniffed).
    /// Returns `false` if suppressed as an echo or the bytes are not a supported image.
    pub fn send_clip_image(&self, image_bytes: Vec<u8>, explicit: bool) -> bool {
        let Some(format) = sniff_image_format(&image_bytes) else {
            return false;
        };
        if explicit {
            self.handle.reset_local_guard();
        }
        let hash = sha256(&image_bytes);
        if self.handle.should_suppress_local_clip(&hash) {
            return false;
        }
        self.handle.send(EngineCommand::SendClipImage {
            format,
            bytes: image_bytes,
        });
        true
    }

    /// Folder where received files are written (Android: app-specific storage; Kotlin moves
    /// finished files into Downloads/MeshLink).
    pub fn set_download_dir(&self, path: String) {
        self.handle.set_download_dir(std::path::PathBuf::from(path));
    }

    /// Send an open file to `to_device_id` (or every connected device when `None`). Takes
    /// ownership of `fd` (e.g. `ParcelFileDescriptor.detachFd()` of a content URI), so large
    /// files are streamed without copying them first. Queued while a target is offline.
    pub fn send_file_fd(
        &self,
        to_device_id: Option<String>,
        fd: i32,
        name: String,
    ) -> Result<(), FfiError> {
        let to = match to_device_id {
            Some(s) => {
                Some(DeviceId::from_base32(&s).map_err(|e| FfiError::InvalidArg(e.to_string()))?)
            }
            None => None,
        };
        if fd < 0 {
            return Err(FfiError::InvalidArg("invalid file descriptor".into()));
        }
        let file = file_from_fd(fd)?;
        self.handle
            .send(EngineCommand::SendFileHandle { to, file, name });
        Ok(())
    }

    /// The device's network changed (Wi-Fi reconnected, Doze exit): retry all peers now.
    pub fn network_changed(&self) {
        self.handle.send(EngineCommand::NetworkChanged);
    }

    /// Number of paired peers (for the UI's setup hints).
    pub fn paired_peer_count(&self) -> u32 {
        self.handle.paired_peers().len() as u32
    }

    /// Snapshot of all paired peers (online and offline).
    pub fn paired_peers(&self) -> Vec<FfiPairedPeer> {
        self.handle
            .paired_peers()
            .iter()
            .map(|p| FfiPairedPeer {
                device_id: p.device_id.to_base32(),
                name: p.name.clone(),
                platform: platform_str(p.platform),
                last_addr: p.last_addr.map(|a| a.to_string()),
            })
            .collect()
    }

    /// Pause or resume all mesh connections.
    pub fn set_paused(&self, paused: bool) {
        self.handle.send(EngineCommand::SetPaused(paused));
    }

    /// Whether mesh connections are currently paused.
    pub fn is_paused(&self) -> bool {
        self.handle.is_paused()
    }

    /// Disconnect an active session with `device_id` without unpairing it.
    pub fn disconnect_peer(&self, device_id: String) {
        if let Ok(id) = DeviceId::from_base32(&device_id) {
            self.handle.send(EngineCommand::DisconnectPeer(id));
        }
    }

    /// Permanently remove `device_id` from the paired peer table and disconnect if active.
    pub fn remove_peer(&self, device_id: String) {
        if let Ok(id) = DeviceId::from_base32(&device_id) {
            self.handle.send(EngineCommand::RemovePeer(id));
        }
    }

    pub fn broadcast_call_event(
        &self,
        call_id: u32,
        state: String,
        number: Option<String>,
        contact_name: Option<String>,
        when_unix_ms: u64,
    ) {
        let st = match state.as_str() {
            "ringing" => CallState::Ringing,
            "offhook" => CallState::OffHook,
            "missed" => CallState::Missed,
            _ => CallState::Idle,
        };
        self.handle
            .send(EngineCommand::BroadcastCallEvent(CallEvent {
                call_id,
                state: st,
                number: number.map(|s| BStr::truncated(&s)),
                contact_name: contact_name.map(|s| BStr::truncated(&s)),
                photo_sha256: None,
                sim_slot: 0,
                when_unix_ms,
            }));
    }

    pub fn send_call_command(
        &self,
        to_device_id: String,
        call_id: u32,
        action: String,
        sms_text: Option<String>,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let act = match action.as_str() {
            "answer" => CallAction::Answer,
            "decline" => CallAction::Decline,
            "silence" => CallAction::Silence,
            "decline_sms" => CallAction::DeclineWithSms,
            "hangup" => CallAction::HangUp,
            "speaker_on" => CallAction::SpeakerOn,
            "speaker_off" => CallAction::SpeakerOff,
            "mute_on" => CallAction::MuteOn,
            "mute_off" => CallAction::MuteOff,
            "bluetooth_on" => CallAction::BluetoothOn,
            "prefer_bluetooth" => CallAction::PreferBluetooth,
            _ => return,
        };
        self.handle.send(EngineCommand::SendCallCommand {
            to,
            cmd: CallCommand {
                call_id,
                action: act,
                sms_text: sms_text.map(|s| BStr::truncated(&s)),
            },
        });
    }

    pub fn broadcast_sms_event(
        &self,
        id: u64,
        thread_id: u64,
        address: String,
        body: String,
        contact_name: Option<String>,
        when_unix_ms: u64,
    ) {
        self.handle.send(EngineCommand::BroadcastSmsEvent(SmsEvent {
            message: SmsMessage {
                id,
                thread_id,
                address: BStr::truncated(&address),
                body: BStr::truncated(&body),
                when_unix_ms,
                outgoing: false,
                read: false,
            },
            contact_name: contact_name.map(|s| BStr::truncated(&s)),
        }));
    }

    pub fn send_sms_command(
        &self,
        to_device_id: String,
        request_id: u32,
        address: String,
        body: String,
        sim_slot: Option<u8>,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendSms {
            to,
            cmd: SmsSendCommand {
                request_id,
                thread_id: None,
                address: BStr::truncated(&address),
                body: BStr::truncated(&body),
                sim_slot,
            },
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn broadcast_notif(
        &self,
        key: String,
        app_package: String,
        app_name: String,
        title: String,
        text: String,
        when_unix_ms: u64,
        actions: Vec<FfiNotifAction>,
        icon_sha256: Option<Vec<u8>>,
    ) {
        let descs: Vec<NotifActionDesc> = actions
            .iter()
            .take(8)
            .map(|a| NotifActionDesc {
                title: BStr::truncated(&a.title),
                is_reply: a.is_reply,
            })
            .collect();
        let hash: Option<[u8; 32]> = icon_sha256.and_then(|v| v.try_into().ok());
        self.handle.send(EngineCommand::BroadcastNotif(NotifPost {
            key: BStr::truncated(&key),
            app_package: BStr::truncated(&app_package),
            app_name: BStr::truncated(&app_name),
            title: BStr::truncated(&title),
            text: BStr::truncated(&text),
            when_unix_ms,
            actions: BVec::new(descs).unwrap_or_default(),
            icon_sha256: hash,
        }));
    }

    pub fn broadcast_notif_removed(&self, key: String) {
        self.handle
            .send(EngineCommand::BroadcastNotifRemoved(NotifRemoved {
                key: BStr::truncated(&key),
            }));
    }

    pub fn send_notif_removed(&self, to_device_id: String, key: String) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendNotifRemoved {
            to,
            removed: NotifRemoved {
                key: BStr::truncated(&key),
            },
        });
    }

    /// Broadcast a cached PNG app icon (≤ 32 KiB) and return its 32-byte SHA-256 hash.
    /// Returns empty if `png_bytes` exceeds the 32 KiB limit (so callers never attach an unsent hash).
    pub fn broadcast_notif_icon(&self, app_package: String, png_bytes: Vec<u8>) -> Vec<u8> {
        let digest = sha256(&png_bytes);
        let Ok(bounded) = BBytes::<32_768>::new(png_bytes) else {
            return Vec::new();
        };
        self.handle
            .send(EngineCommand::BroadcastNotifIcon(NotifIcon {
                app_package: BStr::truncated(&app_package),
                sha256: digest,
                png_bytes: bounded,
            }));
        digest.to_vec()
    }

    pub fn send_screen_control(
        &self,
        to_device_id: Option<String>,
        action: String,
        width: u16,
        height: u16,
        fps: u8,
    ) {
        let to = match to_device_id {
            Some(s) => match DeviceId::from_base32(&s) {
                Ok(id) => Some(id),
                Err(_) => return,
            },
            None => None,
        };
        let act = match action.as_str() {
            "start_offer" => ScreenAction::StartOffer,
            "request_start" => ScreenAction::RequestStart,
            _ => ScreenAction::Stop,
        };
        self.handle.send(EngineCommand::SendScreenControl {
            to,
            ctl: ScreenControl {
                action: act,
                width,
                height,
                fps,
            },
        });
    }

    pub fn broadcast_screen_frame(
        &self,
        seq: u32,
        width: u16,
        height: u16,
        format: String,
        data: Vec<u8>,
    ) {
        let fmt = match format.as_str() {
            "png" => ImageFormat::Png,
            "webp" => ImageFormat::WebpLossy,
            _ => ImageFormat::Jpeg,
        };
        if let Ok(bounded) = BBytes::new(data) {
            self.handle
                .send(EngineCommand::BroadcastScreenFrame(ScreenFrame {
                    seq,
                    width,
                    height,
                    format: fmt,
                    data: bounded,
                }));
        }
    }

    pub fn send_notif_action(
        &self,
        to_device_id: String,
        key: String,
        action_index: u8,
        reply: Option<String>,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendNotifAction {
            to,
            action: NotifAction {
                key: BStr::truncated(&key),
                action_index,
                reply: reply.map(|s| BStr::truncated(&s)),
            },
        });
    }

    pub fn send_hotspot_cmd(&self, to_device_id: String, start: bool) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendHotspotCmd {
            to,
            cmd: HotspotWakeCommand {
                action: if start {
                    HotspotAction::Start
                } else {
                    HotspotAction::Stop
                },
                mode: HotspotMode::P2pGroup,
            },
        });
    }

    pub fn send_hotspot_info(&self, to_device_id: String, info: FfiHotspotInfo) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let Ok(ip) = info.go_ip.parse::<Ipv4Addr>() else {
            return;
        };
        self.handle.send(EngineCommand::SendHotspotInfo {
            to,
            info: HotspotInfo {
                ssid: BStr::truncated(&info.ssid),
                passphrase: BStr::truncated(&info.passphrase),
                band: WifiBand::Ghz5,
                mode: HotspotMode::P2pGroup,
                go_ipv4: ip.octets(),
                port: info.port,
                expires_unix: info.expires_unix,
            },
        });
    }

    pub fn send_ring(&self, to_device_id: String, start: bool) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendRing { to, start });
    }

    pub fn send_dial(&self, to_device_id: String, number: String, sim_slot: Option<u8>) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::SendDial {
            to,
            cmd: DialCommand {
                number: BStr::truncated(&number),
                sim_slot,
            },
        });
    }

    pub fn request_contacts(&self, to_device_id: String, offset: u32, limit: u16) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::RequestContacts {
            to,
            req: ContactsReq { offset, limit },
        });
    }

    pub fn send_contacts_resp(
        &self,
        to_device_id: String,
        offset: u32,
        contacts: Vec<FfiContact>,
        more: bool,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let list: Vec<ContactEntry> = contacts
            .into_iter()
            .take(200)
            .map(|c| ContactEntry {
                name: BStr::truncated(&c.name),
                number: BStr::truncated(&c.number),
                label: c.label.map(|l| BStr::truncated(&l)),
            })
            .collect();
        if let Ok(bvec) = BVec::new(list) {
            self.handle.send(EngineCommand::SendContactsResp {
                to,
                resp: ContactsResp {
                    offset,
                    contacts: bvec,
                    more,
                },
            });
        }
    }

    pub fn request_call_log(&self, to_device_id: String, before_unix_ms: Option<u64>, limit: u16) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        self.handle.send(EngineCommand::RequestCallLog {
            to,
            req: CallLogReq {
                before_unix_ms,
                limit,
            },
        });
    }

    pub fn send_call_log_resp(
        &self,
        to_device_id: String,
        entries: Vec<FfiCallLogEntry>,
        more: bool,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let list: Vec<CallLogEntry> = entries
            .into_iter()
            .take(50)
            .map(|e| CallLogEntry {
                number: BStr::truncated(&e.number),
                contact_name: e.contact_name.map(|n| BStr::truncated(&n)),
                kind: match e.kind.as_str() {
                    "incoming" => CallLogKind::Incoming,
                    "outgoing" => CallLogKind::Outgoing,
                    "missed" => CallLogKind::Missed,
                    "rejected" => CallLogKind::Rejected,
                    "blocked" => CallLogKind::Blocked,
                    _ => CallLogKind::Incoming,
                },
                when_unix_ms: e.when_unix_ms,
                duration_s: e.duration_s,
            })
            .collect();
        if let Ok(bvec) = BVec::new(list) {
            self.handle.send(EngineCommand::SendCallLogResp {
                to,
                resp: CallLogResp {
                    entries: bvec,
                    more,
                },
            });
        }
    }

    /// Phone → all peers: Bluetooth / call-audio readiness (`CALL_AUDIO`).
    ///
    /// `route` is one of `"idle" | "earpiece" | "speaker" | "bluetooth" | "wired"`.
    pub fn broadcast_call_audio_status(
        &self,
        bluetooth_on: bool,
        hfp_connected: Vec<String>,
        sco_device: Option<String>,
        route: String,
        in_call: bool,
    ) {
        let addrs: Vec<_> = hfp_connected
            .iter()
            .take(4)
            .map(|a| BStr::truncated(&a.to_ascii_uppercase()))
            .collect();
        let Ok(hfp_connected) = BVec::new(addrs) else {
            return;
        };
        let route = match route.as_str() {
            "earpiece" => AudioRoute::Earpiece,
            "speaker" => AudioRoute::Speaker,
            "bluetooth" => AudioRoute::Bluetooth,
            "wired" => AudioRoute::Wired,
            _ => AudioRoute::Idle,
        };
        self.handle
            .send(EngineCommand::BroadcastCallAudioStatus(CallAudioStatus {
                bluetooth_on,
                hfp_connected,
                sco_device: sco_device.map(|d| BStr::truncated(&d.to_ascii_uppercase())),
                route,
                in_call,
            }));
    }

    /// List a folder another device shares.
    pub fn request_fs_list(
        &self,
        to_device_id: String,
        request_id: u32,
        path: String,
        offset: u32,
    ) -> bool {
        let (Ok(to), Ok(path)) = (DeviceId::from_base32(&to_device_id), BStr::new(path)) else {
            return false;
        };
        self.handle.send(EngineCommand::RequestFsList {
            to,
            req: FsListReq {
                request_id,
                path,
                offset,
                limit: 100,
            },
        });
        true
    }

    /// Ask another device to send one shared file.
    pub fn request_fs_file(&self, to_device_id: String, request_id: u32, path: String) -> bool {
        let (Ok(to), Ok(path)) = (DeviceId::from_base32(&to_device_id), BStr::new(path)) else {
            return false;
        };
        self.handle.send(EngineCommand::RequestFsFile {
            to,
            req: FsGet { request_id, path },
        });
        true
    }

    /// Reply to `on_fs_list_req` (up to 100 entries), or refuse it or an `on_fs_get`.
    pub fn send_fs_list_resp(
        &self,
        to_device_id: String,
        request_id: u32,
        entries: Vec<FfiFsEntry>,
        more: bool,
        error: Option<String>,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let list: Vec<FsEntry> = entries
            .into_iter()
            .take(100)
            .filter_map(|e| {
                Some(FsEntry {
                    path: BStr::new(e.path).ok()?,
                    name: BStr::truncated(&e.name),
                    is_dir: e.is_dir,
                    size: e.size,
                    modified_unix_ms: e.modified_unix_ms,
                    has_thumb: e.has_thumb,
                })
            })
            .collect();
        if let Ok(entries) = BVec::new(list) {
            self.handle.send(EngineCommand::SendFsListResp {
                to,
                resp: FsListResp {
                    request_id,
                    entries,
                    more,
                    error: error.map(|e| BStr::truncated(&e)),
                },
            });
        }
    }

    /// Reply to `on_fs_thumb_req`; previews over the wire limit are dropped.
    pub fn send_fs_thumb(&self, to_device_id: String, path: String, png: Vec<u8>) {
        let (Ok(to), Ok(path)) = (DeviceId::from_base32(&to_device_id), BStr::new(path)) else {
            return;
        };
        let png = BBytes::new(png).unwrap_or_default();
        self.handle.send(EngineCommand::SendFsThumb {
            to,
            resp: FsThumbResp { path, png },
        });
    }

    /// Reply to `on_sms_threads_req` with up to 50 conversations.
    pub fn send_sms_threads_resp(
        &self,
        to_device_id: String,
        threads: Vec<FfiSmsThread>,
        more: bool,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let list: Vec<SmsThread> = threads
            .into_iter()
            .take(50)
            .filter_map(|t| {
                let addrs: Vec<_> = t
                    .addresses
                    .iter()
                    .take(8)
                    .map(|a| BStr::truncated(a))
                    .collect();
                Some(SmsThread {
                    thread_id: t.thread_id,
                    addresses: BVec::new(addrs).ok()?,
                    contact_name: t.contact_name.map(|n| BStr::truncated(&n)),
                    snippet: BStr::truncated(&t.snippet),
                    last_unix_ms: t.last_unix_ms,
                    unread: t.unread,
                })
            })
            .collect();
        if let Ok(threads) = BVec::new(list) {
            self.handle.send(EngineCommand::SendSmsThreadsResp {
                to,
                resp: SmsThreadsResp { threads, more },
            });
        }
    }

    /// Reply to `on_sms_msgs_req` with up to 100 messages of one conversation.
    pub fn send_sms_msgs_resp(
        &self,
        to_device_id: String,
        thread_id: u64,
        messages: Vec<FfiSmsMessage>,
        more: bool,
    ) {
        let Ok(to) = DeviceId::from_base32(&to_device_id) else {
            return;
        };
        let list: Vec<SmsMessage> = messages
            .into_iter()
            .take(100)
            .map(|m| SmsMessage {
                id: m.id,
                thread_id: m.thread_id,
                address: BStr::truncated(&m.address),
                body: BStr::truncated(&m.body),
                when_unix_ms: m.when_unix_ms,
                outgoing: m.outgoing,
                read: m.read,
            })
            .collect();
        if let Ok(messages) = BVec::new(list) {
            self.handle.send(EngineCommand::SendSmsMsgsResp {
                to,
                resp: SmsMsgsResp {
                    thread_id,
                    messages,
                    more,
                },
            });
        }
    }

    /// Verify an incoming BLE GATT `CMD` write using the paired peer's `pair_key` and replay cache.
    pub fn verify_ble_wake_cmd(
        &self,
        raw_cmd: Vec<u8>,
        now_unix: u64,
    ) -> Result<FfiWakeCmd, FfiError> {
        let cmd = WakeCmd::from_bytes(&raw_cmd).map_err(|e| FfiError::Proto(e.to_string()))?;
        let peers = self.handle.paired_peers();
        let peer = peers
            .get(&cmd.device_id)
            .ok_or_else(|| FfiError::Crypto("unknown BLE device_id".into()))?;
        let mut cache = self
            .ble_nonces
            .lock()
            .map_err(|_| FfiError::Engine("nonce cache poisoned".into()))?;
        verify_wake_cmd(&peer.pair_key, &cmd, now_unix, &mut cache)
            .map_err(|e| FfiError::Crypto(e.to_string()))?;
        Ok(FfiWakeCmd {
            op: cmd.op.to_u8(),
            device_id: cmd.device_id.to_base32(),
            unix_time: cmd.unix_time,
        })
    }

    /// Encrypt a `HotspotInfo` response for the BLE GATT `RESP` notification.
    pub fn encrypt_ble_hotspot_resp(
        &self,
        to_device_id: String,
        info: FfiHotspotInfo,
    ) -> Result<Vec<u8>, FfiError> {
        let id = DeviceId::from_base32(&to_device_id)
            .map_err(|e| FfiError::InvalidArg(e.to_string()))?;
        let ip: Ipv4Addr = info
            .go_ip
            .parse()
            .map_err(|_| FfiError::InvalidArg("invalid IPv4".into()))?;
        let peers = self.handle.paired_peers();
        let peer = peers
            .get(&id)
            .ok_or_else(|| FfiError::Crypto("unknown peer".into()))?;
        let proto_info = HotspotInfo {
            ssid: BStr::truncated(&info.ssid),
            passphrase: BStr::truncated(&info.passphrase),
            band: WifiBand::Ghz5,
            mode: HotspotMode::P2pGroup,
            go_ipv4: ip.octets(),
            port: info.port,
            expires_unix: info.expires_unix,
        };
        encrypt_hotspot_resp(&peer.pair_key, &proto_info)
            .map_err(|e| FfiError::Crypto(e.to_string()))
    }

    /// Device id of the paired Android phone, if any (the BLE wake target for a Tablet).
    pub fn paired_phone_id(&self) -> Option<String> {
        self.handle
            .paired_peers()
            .iter()
            .find(|p| p.platform == Platform::AndroidPhone)
            .map(|p| p.device_id.to_base32())
    }

    /// Sign a BLE wake command for the paired peer `to_device_id` (Tablet waking the Phone).
    /// The pair key never leaves the engine.
    pub fn sign_ble_wake_cmd(
        &self,
        to_device_id: String,
        op: u8,
        now_unix: u64,
    ) -> Result<Vec<u8>, FfiError> {
        let id = DeviceId::from_base32(&to_device_id)
            .map_err(|e| FfiError::InvalidArg(e.to_string()))?;
        let peers = self.handle.paired_peers();
        let peer = peers
            .get(&id)
            .ok_or_else(|| FfiError::Crypto("unknown peer".into()))?;
        let cmd = sign_wake_cmd(
            &peer.pair_key,
            WakeOp::from_u8(op),
            self.handle.local_device_id(),
            now_unix,
        )
        .map_err(|e| FfiError::Crypto(e.to_string()))?;
        Ok(cmd.to_bytes().to_vec())
    }

    /// Decrypt a (reassembled) BLE `RESP` from the paired peer `from_device_id`.
    pub fn decrypt_ble_hotspot_resp(
        &self,
        from_device_id: String,
        encrypted: Vec<u8>,
    ) -> Result<FfiHotspotInfo, FfiError> {
        let id = DeviceId::from_base32(&from_device_id)
            .map_err(|e| FfiError::InvalidArg(e.to_string()))?;
        let peers = self.handle.paired_peers();
        let peer = peers
            .get(&id)
            .ok_or_else(|| FfiError::Crypto("unknown peer".into()))?;
        let info = decrypt_hotspot_resp(&peer.pair_key, &encrypted)
            .map_err(|e| FfiError::Crypto(e.to_string()))?;
        Ok(FfiHotspotInfo {
            ssid: info.ssid.into_string(),
            passphrase: info.passphrase.into_string(),
            go_ip: Ipv4Addr::from(info.go_ipv4).to_string(),
            port: info.port,
            expires_unix: info.expires_unix,
        })
    }

    pub fn shutdown(&self) {
        self.handle.send(EngineCommand::Shutdown);
    }
}

/// Encode `text` as a QR code for display: byte 0 = side length `n` (modules), followed by
/// `n * n` bytes (row-major, 1 = dark). Used for phone ↔ tablet pairing screens.
#[uniffi::export]
pub fn qr_code_modules(text: String) -> Result<Vec<u8>, FfiError> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| FfiError::InvalidArg(e.to_string()))?;
    let n = code.width();
    let side = u8::try_from(n).map_err(|_| FfiError::InvalidArg("QR too large".into()))?;
    let mut out = Vec::with_capacity(1 + n * n);
    out.push(side);
    out.extend(
        code.to_colors()
            .into_iter()
            .map(|c| u8::from(c == qrcode::Color::Dark)),
    );
    Ok(out)
}

/// Stateless BLE helpers for Android clients (e.g. Tablet waking Phone over BLE).
#[uniffi::export]
pub fn ble_rotating_tag(mesh_key: Vec<u8>, unix_secs: u64) -> Result<Vec<u8>, FfiError> {
    let key: [u8; 32] = mesh_key
        .try_into()
        .map_err(|_| FfiError::InvalidArg("mesh_key must be 32 bytes".into()))?;
    Ok(rotating_tag(&key, unix_secs).to_vec())
}

#[uniffi::export]
pub fn ble_matches_rotating_tag(mesh_key: Vec<u8>, tag: Vec<u8>, now_unix: u64) -> bool {
    let Ok(key): Result<[u8; 32], _> = mesh_key.try_into() else {
        return false;
    };
    matches_rotating_tag(&key, &tag, now_unix)
}

#[uniffi::export]
pub fn ble_sign_wake_cmd(
    pair_key: Vec<u8>,
    op: u8,
    device_id: String,
    now_unix: u64,
) -> Result<Vec<u8>, FfiError> {
    let key: [u8; 32] = pair_key
        .try_into()
        .map_err(|_| FfiError::InvalidArg("pair_key must be 32 bytes".into()))?;
    let id = DeviceId::from_base32(&device_id).map_err(|e| FfiError::InvalidArg(e.to_string()))?;
    let cmd = sign_wake_cmd(&key, WakeOp::from_u8(op), id, now_unix)
        .map_err(|e| FfiError::Crypto(e.to_string()))?;
    Ok(cmd.to_bytes().to_vec())
}

#[uniffi::export]
pub fn ble_decrypt_hotspot_resp(
    pair_key: Vec<u8>,
    encrypted: Vec<u8>,
) -> Result<FfiHotspotInfo, FfiError> {
    let key: [u8; 32] = pair_key
        .try_into()
        .map_err(|_| FfiError::InvalidArg("pair_key must be 32 bytes".into()))?;
    let info =
        decrypt_hotspot_resp(&key, &encrypted).map_err(|e| FfiError::Crypto(e.to_string()))?;
    Ok(FfiHotspotInfo {
        ssid: info.ssid.into_string(),
        passphrase: info.passphrase.into_string(),
        go_ip: Ipv4Addr::from(info.go_ipv4).to_string(),
        port: info.port,
        expires_unix: info.expires_unix,
    })
}

#[cfg(unix)]
fn file_from_fd(fd: i32) -> Result<std::fs::File, FfiError> {
    use std::os::fd::FromRawFd;
    // SAFETY: the caller (Kotlin `ParcelFileDescriptor.detachFd()`) transfers sole ownership
    // of an open, valid descriptor to us; `File` closes it exactly once on drop.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

#[cfg(not(unix))]
fn file_from_fd(_fd: i32) -> Result<std::fs::File, FfiError> {
    Err(FfiError::InvalidArg(
        "file descriptors are only supported on Android".into(),
    ))
}

/// Identify an encoded image by its magic bytes.
fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebpLossy)
    } else {
        None
    }
}

fn platform_str(p: Platform) -> String {
    match p {
        Platform::MacOs => "macos".into(),
        Platform::Windows => "windows".into(),
        Platform::AndroidPhone => "android_phone".into(),
        Platform::AndroidTablet => "android_tablet".into(),
        Platform::Unknown(v) => format!("unknown_{v}"),
    }
}

fn dispatch_event(cb: &dyn EngineCallback, ev: EngineEvent) {
    match ev {
        EngineEvent::Listening(addr) => cb.on_listening(addr.port()),
        EngineEvent::PeerConnected(p) => cb.on_peer_connected(FfiPeer {
            device_id: p.device_id.to_base32(),
            name: p.name,
            platform: platform_str(p.platform),
            addr: p.addr.to_string(),
            battery_percent: p.battery_percent,
        }),
        EngineEvent::PeerDisconnected(id) => cb.on_peer_disconnected(id.to_base32()),
        EngineEvent::Paired(p) => cb.on_paired(
            p.device_id.to_base32(),
            p.name,
            platform_str(p.platform),
            p.pair_key.to_vec(),
        ),
        EngineEvent::PeerRemoved(id) => cb.on_peer_removed(id.to_base32()),
        EngineEvent::PausedChanged(_) => {}
        EngineEvent::ClipTextReceived {
            from,
            from_name,
            text,
            ..
        } => {
            cb.on_clip_text(from.to_base32(), from_name, text);
        }
        EngineEvent::ClipImageReceived {
            from,
            from_name,
            format,
            width,
            height,
            bytes,
            ..
        } => {
            let png = if matches!(format, ImageFormat::WebpLossless | ImageFormat::WebpLossy) {
                webp_to_png(&bytes).map(|(p, _, _)| p).unwrap_or(bytes)
            } else {
                bytes
            };
            cb.on_clip_image(from.to_base32(), from_name, width, height, png);
        }
        EngineEvent::CallEventReceived { from, event } => {
            let st = match event.state {
                CallState::Ringing => "ringing",
                CallState::OffHook => "offhook",
                CallState::Missed => "missed",
                _ => "idle",
            };
            cb.on_call_event(
                from.to_base32(),
                event.call_id,
                st.into(),
                event.number.map(|s| s.into_string()),
                event.contact_name.map(|s| s.into_string()),
            );
        }
        EngineEvent::CallCommandReceived { from, cmd } => {
            let act = match cmd.action {
                CallAction::Answer => "answer",
                CallAction::Decline => "decline",
                CallAction::Silence => "silence",
                CallAction::DeclineWithSms => "decline_sms",
                CallAction::HangUp => "hangup",
                CallAction::SpeakerOn => "speaker_on",
                CallAction::SpeakerOff => "speaker_off",
                CallAction::MuteOn => "mute_on",
                CallAction::MuteOff => "mute_off",
                CallAction::BluetoothOn => "bluetooth_on",
                CallAction::PreferBluetooth => "prefer_bluetooth",
                CallAction::Unknown(_) => "unknown",
            };
            cb.on_call_command(
                from.to_base32(),
                cmd.call_id,
                act.into(),
                cmd.sms_text.map(|s| s.into_string()),
            );
        }
        EngineEvent::DialReceived { from, cmd } => {
            cb.on_dial_command(from.to_base32(), cmd.number.into_string(), cmd.sim_slot);
        }
        EngineEvent::ContactsReqReceived { from, req } => {
            cb.on_contacts_req(from.to_base32(), req.offset, req.limit);
        }
        EngineEvent::ContactsRespReceived { from, resp } => {
            let contacts = resp
                .contacts
                .into_vec()
                .into_iter()
                .map(|c| FfiContact {
                    name: c.name.into_string(),
                    number: c.number.into_string(),
                    label: c.label.map(|l| l.into_string()),
                })
                .collect();
            cb.on_contacts_resp(from.to_base32(), resp.offset, contacts, resp.more);
        }
        EngineEvent::CallLogReqReceived { from, req } => {
            cb.on_call_log_req(from.to_base32(), req.before_unix_ms, req.limit);
        }
        EngineEvent::CallLogRespReceived { from, resp } => {
            let entries = resp
                .entries
                .into_vec()
                .into_iter()
                .map(|e| {
                    let kind = match e.kind {
                        CallLogKind::Incoming => "incoming",
                        CallLogKind::Outgoing => "outgoing",
                        CallLogKind::Missed => "missed",
                        CallLogKind::Rejected => "rejected",
                        CallLogKind::Blocked => "blocked",
                        CallLogKind::Unknown(_) => "incoming",
                    };
                    FfiCallLogEntry {
                        number: e.number.into_string(),
                        contact_name: e.contact_name.map(|n| n.into_string()),
                        kind: kind.into(),
                        when_unix_ms: e.when_unix_ms,
                        duration_s: e.duration_s,
                    }
                })
                .collect();
            cb.on_call_log_resp(from.to_base32(), entries, resp.more);
        }
        EngineEvent::SmsEventReceived { from, event } => {
            cb.on_sms_event(
                from.to_base32(),
                event.message.thread_id,
                event.message.address.into_string(),
                event.message.body.into_string(),
                event.contact_name.map(|s| s.into_string()),
            );
        }
        EngineEvent::FsListReqReceived { from, req } => cb.on_fs_list_req(
            from.to_base32(),
            req.request_id,
            req.path.into_string(),
            req.offset,
            req.limit,
        ),
        EngineEvent::FsListRespReceived { from, resp } => cb.on_fs_list_resp(
            from.to_base32(),
            resp.request_id,
            resp.entries
                .into_vec()
                .into_iter()
                .map(|e| FfiFsEntry {
                    path: e.path.into_string(),
                    name: e.name.into_string(),
                    is_dir: e.is_dir,
                    size: e.size,
                    modified_unix_ms: e.modified_unix_ms,
                    has_thumb: e.has_thumb,
                })
                .collect(),
            resp.more,
            resp.error.map(|e| e.into_string()),
        ),
        EngineEvent::FsGetReceived { from, req } => {
            cb.on_fs_get(from.to_base32(), req.request_id, req.path.into_string());
        }
        EngineEvent::FsThumbReqReceived { from, req } => {
            cb.on_fs_thumb_req(from.to_base32(), req.path.into_string());
        }
        // Android never asks for previews.
        EngineEvent::FsThumbRespReceived { .. } => {}
        EngineEvent::SmsThreadsReqReceived { from, req } => {
            cb.on_sms_threads_req(from.to_base32(), req.offset, req.limit);
        }
        EngineEvent::SmsMsgsReqReceived { from, req } => {
            cb.on_sms_msgs_req(
                from.to_base32(),
                req.thread_id,
                req.before_unix_ms,
                req.limit,
            );
        }
        // Phone-originated; the tablet routes calls through the phone and does not need it.
        EngineEvent::CallAudioStatusReceived { .. } => {}
        // Android only serves SMS history; conversation views live on the desktop Hub.
        EngineEvent::SmsThreadsRespReceived { .. } | EngineEvent::SmsMsgsRespReceived { .. } => {}
        EngineEvent::SmsSendReceived { from, cmd } => {
            cb.on_sms_send(
                from.to_base32(),
                cmd.request_id,
                cmd.address.into_string(),
                cmd.body.into_string(),
                cmd.sim_slot,
            );
        }
        EngineEvent::NotifReceived { from, notif } => {
            let actions = notif
                .actions
                .into_vec()
                .into_iter()
                .map(|a| FfiNotifAction {
                    title: a.title.into_string(),
                    is_reply: a.is_reply,
                })
                .collect();
            cb.on_notif_post(
                from.to_base32(),
                notif.key.into_string(),
                notif.app_package.into_string(),
                notif.app_name.into_string(),
                notif.title.into_string(),
                notif.text.into_string(),
                actions,
                notif.icon_sha256.map(|h| h.to_vec()),
            );
        }
        EngineEvent::NotifRemovedReceived { from, key } => {
            cb.on_notif_removed(from.to_base32(), key);
        }
        EngineEvent::NotifIconReceived { from, icon } => {
            cb.on_notif_icon(
                from.to_base32(),
                icon.app_package.into_string(),
                icon.sha256.to_vec(),
                icon.png_bytes.into_vec(),
            );
        }
        EngineEvent::NotifActionReceived { from, action } => {
            cb.on_notif_action(
                from.to_base32(),
                action.key.into_string(),
                action.action_index,
                action.reply.map(|s| s.into_string()),
            );
        }
        EngineEvent::ScreenControlReceived { from, ctl } => {
            let act = match ctl.action {
                ScreenAction::StartOffer => "start_offer",
                ScreenAction::RequestStart => "request_start",
                _ => "stop",
            };
            cb.on_screen_control(from.to_base32(), act.into(), ctl.width, ctl.height, ctl.fps);
        }
        EngineEvent::ScreenFrameReceived { from, frame } => {
            let fmt = match frame.format {
                ImageFormat::Png => "png",
                ImageFormat::WebpLossy | ImageFormat::WebpLossless => "webp",
                _ => "jpeg",
            };
            cb.on_screen_frame(
                from.to_base32(),
                frame.seq,
                frame.width,
                frame.height,
                fmt.into(),
                frame.data.into_vec(),
            );
        }
        EngineEvent::HotspotCmdReceived { from, cmd } => {
            let mode = match cmd.mode {
                HotspotMode::P2pGroup => "p2p",
                HotspotMode::LocalOnly => "lohs",
                HotspotMode::Tether => "tether",
                HotspotMode::Unknown(_) => "p2p",
            };
            cb.on_hotspot_cmd(
                from.to_base32(),
                cmd.action == HotspotAction::Start,
                mode.into(),
            );
        }
        EngineEvent::HotspotInfoReceived { from, info } => {
            cb.on_hotspot_info(
                from.to_base32(),
                FfiHotspotInfo {
                    ssid: info.ssid.into_string(),
                    passphrase: info.passphrase.into_string(),
                    go_ip: Ipv4Addr::from(info.go_ipv4).to_string(),
                    port: info.port,
                    expires_unix: info.expires_unix,
                },
            );
        }
        EngineEvent::RingReceived { from, start } => cb.on_ring(from.to_base32(), start),
        EngineEvent::FileIncoming {
            from,
            file_id,
            name,
            size,
        } => cb.on_file_incoming(from.to_base32(), file_id, name, size),
        EngineEvent::FileProgress {
            peer,
            file_id,
            name,
            done,
            total,
            incoming,
        } => cb.on_file_progress(peer.to_base32(), file_id, name, done, total, incoming),
        EngineEvent::FileReceived {
            from,
            file_id,
            name,
            path,
            size,
        } => cb.on_file_received(
            from.to_base32(),
            file_id,
            name,
            path.to_string_lossy().into_owned(),
            size,
        ),
        EngineEvent::FileFailed {
            from,
            file_id,
            name,
            reason,
        } => cb.on_file_failed(from.to_base32(), file_id, name, reason),
        EngineEvent::FileSent {
            to,
            file_id,
            name,
            ok,
            reason,
        } => cb.on_file_sent(to.to_base32(), file_id, name, ok, reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_modules_encode_a_pairing_uri() {
        let m = qr_code_modules("meshlink://pair?v=1&id=TEST".into()).unwrap();
        let n = usize::from(m[0]);
        assert!(n >= 21 && (n - 17) % 4 == 0, "valid QR version size");
        assert_eq!(m.len(), 1 + n * n);
        assert!(m[1..].iter().all(|&b| b <= 1));
    }
}
