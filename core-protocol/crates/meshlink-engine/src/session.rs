//! High-level async mesh session engine (designed for `tokio` `current_thread` runtime).

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use meshlink_crypto::{fill_random, random_key32, Handshake, IdentityKeyPair};
use meshlink_proto::chunk::{sha256, BlobAssembler, Reassembler};
use meshlink_proto::limits::MAX_PAYLOAD;
use meshlink_proto::msg::{
    types, CallAudioStatus, CallCommand, CallEvent, CallLogReq, CallLogResp, Caps, ClipMeta,
    ClipboardImage, ClipboardText, ContactsReq, ContactsResp, DeviceHello, DialCommand, ErrorCode,
    ErrorMsg, FileAccept, FileDone, FileOffer, FsGet, FsListReq, FsListResp, FsThumbReq,
    FsThumbResp, HotspotInfo, HotspotWakeCommand, ImageFormat, NotifAction, NotifIcon, NotifPost,
    NotifRemoved, PeerRoster, PeerRosterEntry, Ping, Platform, Pong, Ring, ScreenControl,
    ScreenFrame, SmsEvent, SmsMsgsReq, SmsMsgsResp, SmsSendCommand, SmsThreadsReq, SmsThreadsResp,
};
use meshlink_proto::pairing::{PairingUri, PAIRING_TTL_SECS};
use meshlink_proto::{BStr, BVec, DeviceId, Flags, Frame, Message, PROTOCOL_VERSION};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::{timeout, MissedTickBehavior};

use crate::clip::ClipDedupe;
use crate::file::{cleanup_partials, InFile, OutFile, SharedOutFile, MAX_FILE_SIZE};
use crate::imaging::{prepare_image_for_wire, ThroughputEwma};
use crate::peer::{should_dial, PairedPeer, PeerTable};
use crate::transport::{accept_noise, connect_noise, HandshakeMode, NoiseStream, NoiseWriter};
use crate::EngineError;

/// Preferred TCP port for MeshLink LAN transport (ARCHITECTURE_PLAN.md §2.1).
pub const DEFAULT_PORT: u16 = 47820;
/// Idle keepalive interval (ARCHITECTURE_PLAN.md §2.2).
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(45);
/// A peer that has sent nothing (not even a PING/PONG) for two keepalive periods is dead.
const PEER_TIMEOUT: Duration = Duration::from_secs(100);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Reconnect backoff (ARCHITECTURE_PLAN.md §2.2: 1 s → 60 s, jittered).
const RECONNECT_MIN: Duration = Duration::from_secs(1);
const RECONNECT_MAX: Duration = Duration::from_secs(60);
/// The side that loses link election waits briefly before dialing so both rarely race.
const NON_PREFERRED_DIAL_DELAY: Duration = Duration::from_millis(1500);
/// A local clip copied this recently is re-sent to a peer that (re)connects, so a copy made
/// while a link was down or half-dead is not lost.
const RESEND_WINDOW: Duration = Duration::from_secs(20);
const RESEND_MAX_IMAGE: usize = 4 * 1024 * 1024;
/// Decrypted inbound frames buffered per peer while the writer is busy (≈ 1 MiB max).
const INBOUND_FRAME_QUEUE: usize = 16;
/// Concurrent inbound image streams accepted per peer.
const MAX_INCOMING_IMAGES: usize = 4;
/// Concurrent inbound file transfers per peer.
const MAX_INCOMING_FILES: usize = 8;
/// Files waiting for one peer (sent when it is online, kept across disconnects).
const MAX_PENDING_FILES_PER_PEER: usize = 64;
/// Minimum interval between progress events for one transfer.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 250 });

/// Configuration for starting [`MeshEngine`].
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub identity: IdentityKeyPair,
    pub device_name: String,
    pub platform: Platform,
    pub caps: Caps,
    pub bind_addr: SocketAddr,
    pub peers: PeerTable,
}

impl EngineConfig {
    pub fn desktop(identity: IdentityKeyPair, device_name: String, platform: Platform) -> Self {
        Self {
            identity,
            device_name,
            platform,
            caps: Caps(
                Caps::CLIP_TEXT
                    | Caps::CLIP_IMAGE
                    | Caps::BLE_WAKE
                    | Caps::FILES
                    | Caps::NOTIFICATIONS
                    | Caps::WEBP
                    | Caps::ZSTD,
            ),
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), DEFAULT_PORT),
            peers: PeerTable::new(),
        }
    }
}

/// Summary of an active peer connection for the UI / tray.
#[derive(Debug, Clone)]
pub struct ConnectedPeerInfo {
    pub device_id: DeviceId,
    pub name: String,
    pub platform: Platform,
    pub addr: SocketAddr,
    pub battery_percent: Option<u8>,
}

/// Events emitted by the engine to the desktop/Android host.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    Listening(SocketAddr),
    PeerConnected(ConnectedPeerInfo),
    PeerDisconnected(DeviceId),
    Paired(PairedPeer),
    /// A paired peer was explicitly removed; callers should persist the updated peer table.
    PeerRemoved(DeviceId),
    /// Mesh connections were paused or resumed.
    PausedChanged(bool),
    ClipTextReceived {
        from: DeviceId,
        from_name: String,
        meta: ClipMeta,
        text: String,
    },
    ClipImageReceived {
        from: DeviceId,
        from_name: String,
        meta: ClipMeta,
        format: ImageFormat,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        sha256: [u8; 32],
        original_sha256: [u8; 32],
    },
    CallEventReceived {
        from: DeviceId,
        event: CallEvent,
    },
    CallCommandReceived {
        from: DeviceId,
        cmd: CallCommand,
    },
    DialReceived {
        from: DeviceId,
        cmd: DialCommand,
    },
    ContactsReqReceived {
        from: DeviceId,
        req: ContactsReq,
    },
    ContactsRespReceived {
        from: DeviceId,
        resp: ContactsResp,
    },
    CallLogReqReceived {
        from: DeviceId,
        req: CallLogReq,
    },
    CallLogRespReceived {
        from: DeviceId,
        resp: CallLogResp,
    },
    /// The phone reported its Bluetooth / call-audio readiness.
    CallAudioStatusReceived {
        from: DeviceId,
        status: CallAudioStatus,
    },
    // Shared-file browsing (`FS_*`).
    FsListReqReceived {
        from: DeviceId,
        req: FsListReq,
    },
    FsListRespReceived {
        from: DeviceId,
        resp: FsListResp,
    },
    FsGetReceived {
        from: DeviceId,
        req: FsGet,
    },
    FsThumbReqReceived {
        from: DeviceId,
        req: FsThumbReq,
    },
    FsThumbRespReceived {
        from: DeviceId,
        resp: FsThumbResp,
    },
    /// A peer asks this phone for a page of SMS conversations.
    SmsThreadsReqReceived {
        from: DeviceId,
        req: SmsThreadsReq,
    },
    /// The phone answered with a page of SMS conversations.
    SmsThreadsRespReceived {
        from: DeviceId,
        resp: SmsThreadsResp,
    },
    /// A peer asks this phone for messages of one conversation.
    SmsMsgsReqReceived {
        from: DeviceId,
        req: SmsMsgsReq,
    },
    /// The phone answered with messages of one conversation.
    SmsMsgsRespReceived {
        from: DeviceId,
        resp: SmsMsgsResp,
    },
    SmsEventReceived {
        from: DeviceId,
        event: SmsEvent,
    },
    SmsSendReceived {
        from: DeviceId,
        cmd: SmsSendCommand,
    },
    NotifReceived {
        from: DeviceId,
        notif: NotifPost,
    },
    NotifRemovedReceived {
        from: DeviceId,
        key: String,
    },
    NotifActionReceived {
        from: DeviceId,
        action: NotifAction,
    },
    NotifIconReceived {
        from: DeviceId,
        icon: NotifIcon,
    },
    ScreenControlReceived {
        from: DeviceId,
        ctl: ScreenControl,
    },
    ScreenFrameReceived {
        from: DeviceId,
        frame: ScreenFrame,
    },
    HotspotCmdReceived {
        from: DeviceId,
        cmd: HotspotWakeCommand,
    },
    HotspotInfoReceived {
        from: DeviceId,
        info: HotspotInfo,
    },
    RingReceived {
        from: DeviceId,
        start: bool,
    },
    /// A peer started sending us a file (auto-accepted from paired devices).
    FileIncoming {
        from: DeviceId,
        file_id: u64,
        name: String,
        size: u64,
    },
    /// Transfer progress (throttled to ~4 per second per transfer).
    FileProgress {
        peer: DeviceId,
        file_id: u64,
        name: String,
        done: u64,
        total: u64,
        incoming: bool,
    },
    /// A file arrived, was SHA-256 verified and saved to `path`.
    FileReceived {
        from: DeviceId,
        file_id: u64,
        name: String,
        path: PathBuf,
        size: u64,
    },
    /// An incoming file failed (partial data is kept for resume unless it was corrupt).
    FileFailed {
        from: DeviceId,
        file_id: u64,
        name: String,
        reason: String,
    },
    /// The peer confirmed (or refused) a file we sent.
    FileSent {
        to: DeviceId,
        file_id: u64,
        name: String,
        ok: bool,
        reason: Option<String>,
    },
}

/// Commands sent from the UI/platform layer into the engine.
#[derive(Debug)]
pub enum EngineCommand {
    /// Broadcast a local text clipboard change to all connected peers.
    SendClipText(String),
    /// Broadcast a local image clipboard change to all connected peers.
    SendClipImage {
        format: ImageFormat,
        bytes: Vec<u8>,
    },
    /// Inform the engine of a discovered mDNS peer address.
    PeerDiscovered {
        device_id: DeviceId,
        addr: SocketAddr,
    },
    /// Connect to a peer using a scanned QR [`PairingUri`].
    PairWithUri(PairingUri),
    /// Broadcast an incoming/ongoing call state from the phone to all peers.
    BroadcastCallEvent(CallEvent),
    /// Send a call command (answer/decline/decline-with-SMS) to a peer.
    SendCallCommand {
        to: DeviceId,
        cmd: CallCommand,
    },
    /// Ask the phone peer to place an outgoing call to `cmd.number`.
    SendDial {
        to: DeviceId,
        cmd: DialCommand,
    },
    /// Request a page of contacts from the phone peer.
    RequestContacts {
        to: DeviceId,
        req: ContactsReq,
    },
    /// Reply with a page of contacts (phone → requester).
    SendContactsResp {
        to: DeviceId,
        resp: ContactsResp,
    },
    /// Request recent call log entries from the phone peer.
    RequestCallLog {
        to: DeviceId,
        req: CallLogReq,
    },
    /// Reply with recent call log entries (phone → requester).
    SendCallLogResp {
        to: DeviceId,
        resp: CallLogResp,
    },
    /// Request a page of SMS conversations from the phone peer.
    RequestSmsThreads {
        to: DeviceId,
        req: SmsThreadsReq,
    },
    /// Reply with a page of SMS conversations (phone → requester).
    SendSmsThreadsResp {
        to: DeviceId,
        resp: SmsThreadsResp,
    },
    /// Request messages of one SMS conversation from the phone peer.
    RequestSmsMsgs {
        to: DeviceId,
        req: SmsMsgsReq,
    },
    /// Reply with messages of one SMS conversation (phone → requester).
    SendSmsMsgsResp {
        to: DeviceId,
        resp: SmsMsgsResp,
    },
    /// Broadcast the phone's Bluetooth / call-audio readiness to all peers.
    BroadcastCallAudioStatus(CallAudioStatus),
    /// Broadcast an incoming SMS event from the phone to all peers.
    BroadcastSmsEvent(SmsEvent),
    /// Send an SMS command to the phone peer.
    SendSms {
        to: DeviceId,
        cmd: SmsSendCommand,
    },
    /// Broadcast a mirrored notification from the phone to all peers.
    BroadcastNotif(NotifPost),
    /// Broadcast a notification dismissal from the phone to all peers.
    BroadcastNotifRemoved(NotifRemoved),
    /// Dismiss a mirrored notification back on the phone peer.
    SendNotifRemoved {
        to: DeviceId,
        removed: NotifRemoved,
    },
    /// Broadcast a small cached PNG app icon for notifications.
    BroadcastNotifIcon(NotifIcon),
    /// Send a notification reply action to the phone peer.
    SendNotifAction {
        to: DeviceId,
        action: NotifAction,
    },
    /// Control live screen sharing (`to: None` = broadcast to all peers).
    SendScreenControl {
        to: Option<DeviceId>,
        ctl: ScreenControl,
    },
    /// Broadcast one encoded live screen frame (drops cleanly if a peer link is congested).
    BroadcastScreenFrame(ScreenFrame),
    /// Send a LAN hotspot command to the phone peer.
    SendHotspotCmd {
        to: DeviceId,
        cmd: HotspotWakeCommand,
    },
    /// Send active hotspot credentials back to a requesting peer.
    SendHotspotInfo {
        to: DeviceId,
        info: HotspotInfo,
    },
    /// Ring a peer device.
    SendRing {
        to: DeviceId,
        start: bool,
    },
    /// The host's network changed (Wi-Fi joined, wake from sleep): retry all peers now.
    NetworkChanged,
    /// Disconnect a currently connected peer without unpairing it.
    DisconnectPeer(DeviceId),
    /// Unpair a device: disconnect it, remove it from `PeerTable`, and emit `PeerRemoved`.
    RemovePeer(DeviceId),
    /// Pause or resume all peer networking (menu-bar & settings Pause/Resume toggle).
    SetPaused(bool),
    /// Send a file from disk. `to: None` = every connected peer; `Some(id)` also queues it
    /// while that peer is offline and delivers it when it reconnects.
    SendFile {
        to: Option<DeviceId>,
        path: PathBuf,
    },
    /// Send an already-open file (Android hands over a content-provider file descriptor).
    SendFileHandle {
        to: Option<DeviceId>,
        file: std::fs::File,
        name: String,
    },
    // Shared-file browsing (`FS_*`): the host decides what, if anything, it shares.
    RequestFsList {
        to: DeviceId,
        req: FsListReq,
    },
    SendFsListResp {
        to: DeviceId,
        resp: FsListResp,
    },
    RequestFsFile {
        to: DeviceId,
        req: FsGet,
    },
    RequestFsThumb {
        to: DeviceId,
        req: FsThumbReq,
    },
    SendFsThumb {
        to: DeviceId,
        resp: FsThumbResp,
    },
    /// Shut down the engine cleanly.
    Shutdown,
}

#[derive(Debug, Clone)]
enum PeerTxMsg {
    Control(Message),
    Image {
        header: ClipboardImage,
        bytes: Vec<u8>,
    },
    /// Offer a file (sent chunk by chunk once the peer accepts).
    File(SharedOutFile),
    /// Live screen-share frame (bounded to 2 in-flight per peer so slow links drop stale frames).
    ScreenFrame(Arc<ScreenFrame>),
}

#[derive(Debug, Clone)]
struct ActivePairing {
    psk: [u8; 32],
    expires_unix: u64,
}

/// One registered (live) session per remote device.
struct ActivePeer {
    /// Unique per session; lets an ending session tell whether it was replaced.
    token: u64,
    /// Which side dialed this TCP connection (for duplicate-link resolution).
    dialer: DeviceId,
    tx: mpsc::UnboundedSender<PeerTxMsg>,
    pending_screen: Arc<AtomicUsize>,
}

type ActiveMap = Arc<Mutex<HashMap<DeviceId, ActivePeer>>>;

struct LastLocalClip {
    at: Instant,
    msg: PeerTxMsg,
}

#[derive(Debug)]
enum Internal {
    /// An outbound IK dial task ended; `connected` is true if its session was registered.
    DialFinished { peer: DeviceId, connected: bool },
    /// A registered session ended without being replaced by a newer one.
    SessionEnded { peer: DeviceId },
    /// A file finished hashing and is ready to offer.
    FileReady {
        to: Option<DeviceId>,
        file: SharedOutFile,
    },
    /// New peers or refreshed addresses arrived via transitive `PEER_ROSTER` gossip.
    PeersGossiped { peers: Vec<DeviceId> },
}

/// Everything a connection task needs, cloned into each spawned task.
#[derive(Clone)]
struct SessionCtx {
    local: IdentityKeyPair,
    hello: DeviceHello,
    listen_port: u16,
    pairing: Arc<Mutex<Option<ActivePairing>>>,
    peers: Arc<Mutex<PeerTable>>,
    dedupe: Arc<Mutex<ClipDedupe>>,
    active: ActiveMap,
    last_local: Arc<Mutex<Option<LastLocalClip>>>,
    event_tx: mpsc::UnboundedSender<EngineEvent>,
    internal_tx: mpsc::UnboundedSender<Internal>,
    tokens: Arc<AtomicU64>,
    download_dir: Arc<Mutex<Option<PathBuf>>>,
    /// Files queued per peer until that peer confirms them (survives disconnects).
    pending_out: Arc<Mutex<HashMap<DeviceId, Vec<SharedOutFile>>>>,
    paused: Arc<AtomicBool>,
}

impl SessionCtx {
    fn local_id(&self) -> DeviceId {
        self.local.device_id()
    }

    fn is_connected(&self, peer: DeviceId) -> bool {
        self.active
            .lock()
            .map(|m| m.contains_key(&peer))
            .unwrap_or(false)
    }
}

/// Per-peer reconnect timers with exponential, jittered backoff. Sleeps only until the
/// earliest due attempt, so a fully connected mesh has no reconnect wakeups at all.
#[derive(Default)]
struct ReconnectScheduler {
    due: HashMap<DeviceId, Instant>,
    delay: HashMap<DeviceId, Duration>,
    dialing: HashSet<DeviceId>,
}

impl ReconnectScheduler {
    fn next_due(&self) -> Option<Instant> {
        self.due.values().min().copied()
    }

    fn schedule_in(&mut self, peer: DeviceId, after: Duration) {
        let at = Instant::now() + after;
        self.due
            .entry(peer)
            .and_modify(|t| {
                if at < *t {
                    *t = at;
                }
            })
            .or_insert(at);
    }

    fn reset(&mut self, peer: DeviceId) {
        self.delay.remove(&peer);
    }

    fn cancel(&mut self, peer: DeviceId) {
        self.due.remove(&peer);
        self.delay.remove(&peer);
    }

    fn clear_all(&mut self) {
        self.due.clear();
        self.delay.clear();
    }

    fn backoff(&mut self, peer: DeviceId) {
        let d = self.delay.get(&peer).copied().unwrap_or(RECONNECT_MIN);
        self.delay.insert(peer, (d * 2).min(RECONNECT_MAX));
        self.schedule_in(peer, jitter(d));
    }

    fn take_due(&mut self, now: Instant) -> Vec<DeviceId> {
        let ids: Vec<DeviceId> = self
            .due
            .iter()
            .filter(|(_, t)| **t <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.due.remove(id);
        }
        ids
    }
}

fn jitter(d: Duration) -> Duration {
    let mut b = [0u8; 2];
    let _ = fill_random(&mut b);
    let frac = f64::from(u16::from_le_bytes(b) % 250) / 1000.0;
    d + d.mul_f64(frac)
}

fn first_dial_delay(local: DeviceId, remote: DeviceId) -> Duration {
    if should_dial(local, remote) {
        Duration::ZERO
    } else {
        NON_PREFERRED_DIAL_DELAY
    }
}

/// Cloneable handle to control a running [`MeshEngine`].
#[derive(Clone)]
pub struct EngineHandle {
    cmd_tx: mpsc::UnboundedSender<EngineCommand>,
    local_id: DeviceId,
    local_pk: [u8; 32],
    listen_port: Arc<Mutex<u16>>,
    pairing: Arc<Mutex<Option<ActivePairing>>>,
    peers: Arc<Mutex<PeerTable>>,
    dedupe: Arc<Mutex<ClipDedupe>>,
    download_dir: Arc<Mutex<Option<PathBuf>>>,
    paused: Arc<AtomicBool>,
}

impl EngineHandle {
    pub fn local_device_id(&self) -> DeviceId {
        self.local_id
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn listen_port(&self) -> u16 {
        self.listen_port.lock().map(|p| *p).unwrap_or(DEFAULT_PORT)
    }

    pub fn send(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Open a 120-second QR pairing window and return the [`PairingUri`] to render as a QR code.
    pub fn start_qr_pairing(
        &self,
        local_addrs: Vec<SocketAddr>,
    ) -> Result<PairingUri, EngineError> {
        let psk = random_key32()?;
        let now = unix_now();
        let expires_unix = now + PAIRING_TTL_SECS;
        if let Ok(mut guard) = self.pairing.lock() {
            *guard = Some(ActivePairing { psk, expires_unix });
        }
        let addrs = if local_addrs.is_empty() {
            vec![SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                self.listen_port(),
            )]
        } else {
            local_addrs
        };
        Ok(PairingUri {
            device_id: self.local_id,
            public_key: self.local_pk,
            psk,
            addrs,
            expires_unix,
        })
    }

    /// Check if a local clipboard hash should be suppressed (loop-prevention echo guard).
    pub fn should_suppress_local_clip(&self, hash: &[u8; 32]) -> bool {
        self.dedupe
            .lock()
            .map(|mut d| d.should_suppress_local(hash))
            .unwrap_or(false)
    }

    /// Record a hash before writing a transcoded or history-recopied item locally.
    pub fn record_echo_hash(&self, hash: [u8; 32]) {
        if let Ok(mut d) = self.dedupe.lock() {
            d.record_echo_hash(hash);
        }
    }

    /// Clear the "identical to the last local copy" guard so an explicit user push
    /// (Quick Settings tile, share sheet, tray re-send) always goes out.
    pub fn reset_local_guard(&self) {
        if let Ok(mut d) = self.dedupe.lock() {
            d.reset_local_guard();
        }
    }

    /// Snapshot of currently paired peers (for persistence or BLE wake key lookup).
    pub fn paired_peers(&self) -> PeerTable {
        self.peers.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Where incoming files are saved. Until this is set, file offers are refused.
    pub fn set_download_dir(&self, dir: PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        cleanup_partials(&dir);
        if let Ok(mut d) = self.download_dir.lock() {
            *d = Some(dir);
        }
    }
}

/// The MeshLink session engine. Call [`MeshEngine::run`] inside a `tokio` `current_thread` runtime.
pub struct MeshEngine {
    config: EngineConfig,
    cmd_rx: mpsc::UnboundedReceiver<EngineCommand>,
    event_tx: mpsc::UnboundedSender<EngineEvent>,
    listen_port: Arc<Mutex<u16>>,
    pairing: Arc<Mutex<Option<ActivePairing>>>,
    peers: Arc<Mutex<PeerTable>>,
    dedupe: Arc<Mutex<ClipDedupe>>,
    download_dir: Arc<Mutex<Option<PathBuf>>>,
    paused: Arc<AtomicBool>,
}

impl MeshEngine {
    pub fn new(config: EngineConfig) -> (Self, EngineHandle, mpsc::UnboundedReceiver<EngineEvent>) {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let local_id = config.identity.device_id();
        let local_pk = *config.identity.public_key();
        let listen_port = Arc::new(Mutex::new(config.bind_addr.port()));
        let pairing = Arc::new(Mutex::new(None));
        let peers = Arc::new(Mutex::new(config.peers.clone()));
        let dedupe = Arc::new(Mutex::new(ClipDedupe::new()));
        let download_dir = Arc::new(Mutex::new(None));
        let paused = Arc::new(AtomicBool::new(false));

        let handle = EngineHandle {
            cmd_tx,
            local_id,
            local_pk,
            listen_port: Arc::clone(&listen_port),
            pairing: Arc::clone(&pairing),
            peers: Arc::clone(&peers),
            dedupe: Arc::clone(&dedupe),
            download_dir: Arc::clone(&download_dir),
            paused: Arc::clone(&paused),
        };
        let engine = Self {
            config,
            cmd_rx,
            event_tx,
            listen_port,
            pairing,
            peers,
            dedupe,
            download_dir,
            paused,
        };
        (engine, handle, event_rx)
    }

    /// Bind the TCP listener and run the engine event loop until [`EngineCommand::Shutdown`].
    pub async fn run(mut self) -> Result<(), EngineError> {
        let listener = match TcpListener::bind(self.config.bind_addr).await {
            Ok(l) => l,
            Err(_) => {
                // Fallback to an OS-assigned port (ARCHITECTURE_PLAN.md §2.1).
                let fallback = SocketAddr::new(self.config.bind_addr.ip(), 0);
                TcpListener::bind(fallback).await?
            }
        };
        let local_addr = listener.local_addr()?;
        if let Ok(mut p) = self.listen_port.lock() {
            *p = local_addr.port();
        }
        let _ = self.event_tx.send(EngineEvent::Listening(local_addr));

        let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<Internal>();
        let ctx = SessionCtx {
            local: self.config.identity.clone(),
            hello: self.local_hello(),
            listen_port: local_addr.port(),
            pairing: Arc::clone(&self.pairing),
            peers: Arc::clone(&self.peers),
            dedupe: Arc::clone(&self.dedupe),
            active: Arc::new(Mutex::new(HashMap::new())),
            last_local: Arc::new(Mutex::new(None)),
            event_tx: self.event_tx.clone(),
            internal_tx,
            tokens: Arc::new(AtomicU64::new(1)),
            download_dir: Arc::clone(&self.download_dir),
            pending_out: Arc::new(Mutex::new(HashMap::new())),
            paused: Arc::clone(&self.paused),
        };
        let local_id = ctx.local_id();
        let ewma = ThroughputEwma::default();
        let mut sched = ReconnectScheduler::default();

        // Reconnect every paired peer with a cached address (both sides try; duplicates are
        // resolved deterministically in `run_peer_session`).
        let cached: Vec<DeviceId> = self
            .peers
            .lock()
            .map(|t| {
                t.iter()
                    .filter(|p| p.last_addr.is_some())
                    .map(|p| p.device_id)
                    .collect()
            })
            .unwrap_or_default();
        for peer in cached {
            sched.schedule_in(peer, first_dial_delay(local_id, peer));
        }

        loop {
            let next_due = sched.next_due();
            let reconnect_timer = async move {
                match next_due {
                    Some(t) => tokio::time::sleep_until(tokio::time::Instant::from_std(t)).await,
                    None => std::future::pending::<()>().await,
                }
            };

            tokio::select! {
                accept_res = listener.accept() => {
                    if let Ok((stream, _addr)) = accept_res {
                        if !ctx.paused.load(Ordering::Relaxed) {
                            spawn_accept(ctx.clone(), stream);
                        }
                    }
                }
                Some(internal) = internal_rx.recv() => {
                    match internal {
                        Internal::DialFinished { peer, connected } => {
                            sched.dialing.remove(&peer);
                            let still_paired = self
                                .peers
                                .lock()
                                .map(|t| t.get(&peer).is_some())
                                .unwrap_or(false);
                            if !connected
                                && !ctx.paused.load(Ordering::Relaxed)
                                && still_paired
                                && !ctx.is_connected(peer)
                            {
                                sched.backoff(peer);
                            }
                        }
                        Internal::FileReady { to, file } => {
                            queue_file(&ctx, to, file);
                        }
                        Internal::SessionEnded { peer } => {
                            let still_paired = self
                                .peers
                                .lock()
                                .map(|t| t.get(&peer).is_some())
                                .unwrap_or(false);
                            if !ctx.paused.load(Ordering::Relaxed)
                                && still_paired
                                && !ctx.is_connected(peer)
                            {
                                sched.reset(peer);
                                sched.schedule_in(peer, RECONNECT_MIN.max(first_dial_delay(local_id, peer)));
                            }
                        }
                        Internal::PeersGossiped { peers } => {
                            if !ctx.paused.load(Ordering::Relaxed) {
                                for peer in peers {
                                    if !ctx.is_connected(peer) && !sched.dialing.contains(&peer) {
                                        sched.reset(peer);
                                        sched.schedule_in(peer, first_dial_delay(local_id, peer));
                                    }
                                }
                            }
                        }
                    }
                }
                _ = reconnect_timer => {
                    for peer in sched.take_due(Instant::now()) {
                        try_dial(&ctx, &mut sched, peer);
                    }
                }
                cmd = self.cmd_rx.recv() => {
                    match cmd {
                        None | Some(EngineCommand::Shutdown) => break,
                        Some(EngineCommand::SendClipText(text)) => {
                            let Ok(btext) = BStr::new(text) else { continue };
                            let meta = match self.dedupe.lock() {
                                Ok(mut d) => d.next_local_meta(local_id),
                                Err(_) => continue,
                            };
                            let msg = PeerTxMsg::Control(Message::ClipboardText(ClipboardText { meta, text: btext }));
                            remember_local(&ctx, &msg);
                            broadcast(&ctx.active, msg);
                        }
                        Some(EngineCommand::SendClipImage { format, bytes }) => {
                            let Ok(prep) = prepare_image_for_wire(bytes, format, &ewma) else { continue };
                            let meta = match self.dedupe.lock() {
                                Ok(mut d) => d.next_local_meta(local_id),
                                Err(_) => continue,
                            };
                            let header = ClipboardImage {
                                meta,
                                format: prep.format,
                                original_format: prep.original_format,
                                width: prep.width,
                                height: prep.height,
                                size: prep.bytes.len() as u64,
                                sha256: prep.sha256,
                                original_sha256: prep.original_sha256,
                            };
                            let msg = PeerTxMsg::Image { header, bytes: prep.bytes };
                            remember_local(&ctx, &msg);
                            broadcast(&ctx.active, msg);
                        }
                        Some(EngineCommand::PeerDiscovered { device_id, addr }) => {
                            let known = self.peers.lock().ok().map(|mut t| {
                                t.get_mut(&device_id).map(|p| p.last_addr = Some(addr)).is_some()
                            }).unwrap_or(false);
                            if known
                                && !ctx.paused.load(Ordering::Relaxed)
                                && !ctx.is_connected(device_id)
                                && !sched.dialing.contains(&device_id)
                            {
                                sched.reset(device_id);
                                sched.schedule_in(device_id, first_dial_delay(local_id, device_id));
                            }
                        }
                        Some(EngineCommand::SendFile { to, path }) => {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "file".into());
                            match std::fs::File::open(&path) {
                                Ok(file) => spawn_prepare_file(&ctx, to, file, name),
                                Err(e) => {
                                    let _ = self.event_tx.send(EngineEvent::FileSent {
                                        to: to.unwrap_or(local_id),
                                        file_id: 0,
                                        name,
                                        ok: false,
                                        reason: Some(format!("cannot open: {e}")),
                                    });
                                }
                            }
                        }
                        Some(EngineCommand::SendFileHandle { to, file, name }) => {
                            spawn_prepare_file(&ctx, to, file, name);
                        }
                        Some(EngineCommand::NetworkChanged) => {
                            if ctx.paused.load(Ordering::Relaxed) {
                                continue;
                            }
                            let ids: Vec<DeviceId> = self.peers.lock().map(|t| t.iter().map(|p| p.device_id).collect()).unwrap_or_default();
                            for id in ids {
                                if !ctx.is_connected(id) && !sched.dialing.contains(&id) {
                                    sched.reset(id);
                                    sched.schedule_in(id, first_dial_delay(local_id, id));
                                }
                            }
                        }
                        Some(EngineCommand::DisconnectPeer(peer)) => {
                            sched.cancel(peer);
                            let removed = ctx
                                .active
                                .lock()
                                .ok()
                                .and_then(|mut m| m.remove(&peer))
                                .is_some();
                            if removed {
                                let _ = self.event_tx.send(EngineEvent::PeerDisconnected(peer));
                            }
                        }
                        Some(EngineCommand::RemovePeer(peer)) => {
                            sched.cancel(peer);
                            let was_paired = self
                                .peers
                                .lock()
                                .ok()
                                .and_then(|mut t| t.remove(&peer))
                                .is_some();
                            if let Ok(mut pending) = ctx.pending_out.lock() {
                                pending.remove(&peer);
                            }
                            let was_active = ctx
                                .active
                                .lock()
                                .ok()
                                .and_then(|mut m| m.remove(&peer))
                                .is_some();
                            if was_active {
                                let _ = self.event_tx.send(EngineEvent::PeerDisconnected(peer));
                            }
                            if was_paired {
                                let _ = self.event_tx.send(EngineEvent::PeerRemoved(peer));
                            }
                        }
                        Some(EngineCommand::SetPaused(paused)) => {
                            ctx.paused.store(paused, Ordering::Relaxed);
                            if paused {
                                sched.clear_all();
                                let dropped: Vec<DeviceId> = ctx
                                    .active
                                    .lock()
                                    .map(|mut m| m.drain().map(|(id, _)| id).collect())
                                    .unwrap_or_default();
                                for id in dropped {
                                    let _ = self.event_tx.send(EngineEvent::PeerDisconnected(id));
                                }
                            } else {
                                let ids: Vec<DeviceId> = self
                                    .peers
                                    .lock()
                                    .map(|t| t.iter().map(|p| p.device_id).collect())
                                    .unwrap_or_default();
                                for id in ids {
                                    if !ctx.is_connected(id) && !sched.dialing.contains(&id) {
                                        sched.reset(id);
                                        sched.schedule_in(id, first_dial_delay(local_id, id));
                                    }
                                }
                            }
                            let _ = self.event_tx.send(EngineEvent::PausedChanged(paused));
                        }
                        Some(EngineCommand::PairWithUri(uri)) => {
                            if uri.is_expired(unix_now()) {
                                continue;
                            }
                            spawn_dial_xxpsk3(ctx.clone(), uri);
                        }
                        Some(EngineCommand::BroadcastCallEvent(event)) => {
                            broadcast(&ctx.active, PeerTxMsg::Control(Message::CallEvent(event)));
                        }
                        Some(EngineCommand::SendCallCommand { to, cmd }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::CallCommand(cmd)));
                        }
                        Some(EngineCommand::SendDial { to, cmd }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::DialCommand(cmd)));
                        }
                        Some(EngineCommand::RequestContacts { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::ContactsReq(req)));
                        }
                        Some(EngineCommand::SendContactsResp { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::ContactsResp(resp)));
                        }
                        Some(EngineCommand::RequestCallLog { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::CallLogReq(req)));
                        }
                        Some(EngineCommand::SendCallLogResp { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::CallLogResp(resp)));
                        }
                        Some(EngineCommand::RequestFsList { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::FsListReq(req)));
                        }
                        Some(EngineCommand::SendFsListResp { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::FsListResp(resp)));
                        }
                        Some(EngineCommand::RequestFsFile { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::FsGet(req)));
                        }
                        Some(EngineCommand::RequestFsThumb { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::FsThumbReq(req)));
                        }
                        Some(EngineCommand::SendFsThumb { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::FsThumbResp(resp)));
                        }
                        Some(EngineCommand::RequestSmsThreads { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::SmsThreadsReq(req)));
                        }
                        Some(EngineCommand::SendSmsThreadsResp { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::SmsThreadsResp(resp)));
                        }
                        Some(EngineCommand::RequestSmsMsgs { to, req }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::SmsMsgsReq(req)));
                        }
                        Some(EngineCommand::SendSmsMsgsResp { to, resp }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::SmsMsgsResp(resp)));
                        }
                        Some(EngineCommand::BroadcastCallAudioStatus(status)) => {
                            broadcast(&ctx.active, PeerTxMsg::Control(Message::CallAudioStatus(status)));
                        }
                        Some(EngineCommand::BroadcastSmsEvent(event)) => {
                            broadcast(&ctx.active, PeerTxMsg::Control(Message::SmsEvent(event)));
                        }
                        Some(EngineCommand::SendSms { to, cmd }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::SmsSendCommand(cmd)));
                        }
                        Some(EngineCommand::BroadcastNotif(notif)) => {
                            broadcast(&ctx.active, PeerTxMsg::Control(Message::NotifPost(notif)));
                        }
                        Some(EngineCommand::BroadcastNotifRemoved(removed)) => {
                            broadcast(
                                &ctx.active,
                                PeerTxMsg::Control(Message::NotifRemoved(removed)),
                            );
                        }
                        Some(EngineCommand::SendNotifRemoved { to, removed }) => {
                            send_to(
                                &ctx.active,
                                to,
                                PeerTxMsg::Control(Message::NotifRemoved(removed)),
                            );
                        }
                        Some(EngineCommand::BroadcastNotifIcon(icon)) => {
                            broadcast(&ctx.active, PeerTxMsg::Control(Message::NotifIcon(icon)));
                        }
                        Some(EngineCommand::SendNotifAction { to, action }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::NotifAction(action)));
                        }
                        Some(EngineCommand::SendScreenControl { to, ctl }) => {
                            let msg = PeerTxMsg::Control(Message::ScreenControl(ctl));
                            match to {
                                Some(peer_id) => send_to(&ctx.active, peer_id, msg),
                                None => broadcast(&ctx.active, msg),
                            }
                        }
                        Some(EngineCommand::BroadcastScreenFrame(frame)) => {
                            broadcast_screen_frame(&ctx.active, frame);
                        }
                        Some(EngineCommand::SendHotspotCmd { to, cmd }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::HotspotWakeCommand(cmd)));
                        }
                        Some(EngineCommand::SendHotspotInfo { to, info }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::HotspotInfo(info)));
                        }
                        Some(EngineCommand::SendRing { to, start }) => {
                            send_to(&ctx.active, to, PeerTxMsg::Control(Message::Ring(Ring { start })));
                        }
                    }
                }
            }
        }
        // Dropping every session sender ends all peer loops cleanly.
        if let Ok(mut m) = ctx.active.lock() {
            m.clear();
        }
        Ok(())
    }

    fn local_hello(&self) -> DeviceHello {
        DeviceHello {
            proto_version: PROTOCOL_VERSION,
            device_id: self.config.identity.device_id(),
            name: BStr::truncated(&self.config.device_name),
            platform: self.config.platform,
            caps: self.config.caps,
            battery: None,
            app_version: BStr::truncated(env!("CARGO_PKG_VERSION")),
        }
    }
}

/// Hash a file on a blocking thread (never stalls the single async thread), then queue it.
fn spawn_prepare_file(ctx: &SessionCtx, to: Option<DeviceId>, file: std::fs::File, name: String) {
    let internal_tx = ctx.internal_tx.clone();
    let event_tx = ctx.event_tx.clone();
    let local = ctx.local_id();
    tokio::task::spawn_blocking(move || {
        let mut id = [0u8; 8];
        let _ = fill_random(&mut id);
        match OutFile::prepare(u64::from_le_bytes(id), &name, file) {
            Ok(f) => {
                let _ = internal_tx.send(Internal::FileReady {
                    to,
                    file: Arc::new(f),
                });
            }
            Err(e) => {
                let _ = event_tx.send(EngineEvent::FileSent {
                    to: to.unwrap_or(local),
                    file_id: 0,
                    name,
                    ok: false,
                    reason: Some(format!("cannot read: {e}")),
                });
            }
        }
    });
}

/// Queue `file` for `to` (or every connected peer) until each peer confirms it.
fn queue_file(ctx: &SessionCtx, to: Option<DeviceId>, file: SharedOutFile) {
    let targets: Vec<DeviceId> = match to {
        Some(id) => vec![id],
        None => ctx
            .active
            .lock()
            .map(|m| m.keys().copied().collect())
            .unwrap_or_default(),
    };
    if targets.is_empty() {
        let _ = ctx.event_tx.send(EngineEvent::FileSent {
            to: ctx.local_id(),
            file_id: file.file_id,
            name: file.name.clone(),
            ok: false,
            reason: Some("no connected device".into()),
        });
        return;
    }
    for peer in targets {
        if let Ok(mut p) = ctx.pending_out.lock() {
            let q = p.entry(peer).or_default();
            if q.len() < MAX_PENDING_FILES_PER_PEER {
                q.push(Arc::clone(&file));
            }
        }
        send_to(&ctx.active, peer, PeerTxMsg::File(Arc::clone(&file)));
    }
}

fn remember_local(ctx: &SessionCtx, msg: &PeerTxMsg) {
    let keep = match msg {
        PeerTxMsg::Image { bytes, .. } => bytes.len() <= RESEND_MAX_IMAGE,
        PeerTxMsg::Control(_) => true,
        PeerTxMsg::File(_) | PeerTxMsg::ScreenFrame(_) => false,
    };
    let at = Instant::now();
    if let Ok(mut g) = ctx.last_local.lock() {
        *g = keep.then(|| LastLocalClip {
            at,
            msg: msg.clone(),
        });
    }
    if keep {
        // Nothing reads the clip after RESEND_WINDOW: drop it then instead of keeping up to
        // RESEND_MAX_IMAGE of image bytes resident while idle (AGENTS.md §1 memory budget).
        let last_local = Arc::clone(&ctx.last_local);
        tokio::spawn(async move {
            tokio::time::sleep(RESEND_WINDOW).await;
            if let Ok(mut g) = last_local.lock() {
                if g.as_ref().is_some_and(|l| l.at == at) {
                    *g = None;
                }
            }
        });
    }
}

fn try_dial(ctx: &SessionCtx, sched: &mut ReconnectScheduler, peer: DeviceId) {
    if ctx.paused.load(Ordering::Relaxed) || sched.dialing.contains(&peer) || ctx.is_connected(peer)
    {
        return;
    }
    let target = ctx.peers.lock().ok().and_then(|t| {
        t.get(&peer)
            .and_then(|p| p.last_addr.map(|a| (p.public_key, a)))
    });
    let Some((pk, addr)) = target else { return };
    sched.dialing.insert(peer);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let connected = dial_ik(&ctx, pk, addr).await;
        let _ = ctx
            .internal_tx
            .send(Internal::DialFinished { peer, connected });
    });
}

async fn dial_ik(ctx: &SessionCtx, peer_pk: [u8; 32], addr: SocketAddr) -> bool {
    let Ok(Ok(stream)) = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await else {
        return false;
    };
    let Ok(hs) = Handshake::initiator_ik(&ctx.local, peer_pk) else {
        return false;
    };
    let Ok(Ok((ns, _))) = timeout(
        HANDSHAKE_TIMEOUT,
        connect_noise(stream, HandshakeMode::Ik, hs),
    )
    .await
    else {
        return false;
    };
    run_peer_session(ctx, ns, true, false).await
}

fn spawn_accept(ctx: SessionCtx, stream: TcpStream) {
    tokio::spawn(async move {
        let active_psk = ctx.pairing.lock().ok().and_then(|mut g| {
            let p = g.as_ref()?;
            if unix_now() > p.expires_unix {
                *g = None;
                None
            } else {
                Some(p.psk)
            }
        });
        let peers_check = Arc::clone(&ctx.peers);
        let hs = timeout(
            HANDSHAKE_TIMEOUT,
            accept_noise(stream, &ctx.local, active_psk, false, move |pk| {
                peers_check
                    .lock()
                    .map(|t| t.find_by_public_key(pk).is_some())
                    .unwrap_or(false)
            }),
        )
        .await;
        let Ok(Ok((ns, mode, _sas))) = hs else {
            return;
        };
        if mode == HandshakeMode::XxPsk3 {
            // One-time PSK consumed (ARCHITECTURE_PLAN.md §2.5).
            if let Ok(mut g) = ctx.pairing.lock() {
                *g = None;
            }
        }
        let _ = run_peer_session(&ctx, ns, false, mode != HandshakeMode::Ik).await;
    });
}

fn spawn_dial_xxpsk3(ctx: SessionCtx, uri: PairingUri) {
    tokio::spawn(async move {
        for addr in uri.addrs.iter().copied() {
            let Ok(Ok(stream)) = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await else {
                continue;
            };
            let Ok(hs) = Handshake::initiator_xxpsk3(&ctx.local, &uri.psk, uri.public_key) else {
                return;
            };
            let Ok(Ok((ns, _))) = timeout(
                HANDSHAKE_TIMEOUT,
                connect_noise(stream, HandshakeMode::XxPsk3, hs),
            )
            .await
            else {
                continue;
            };
            let _ = run_peer_session(&ctx, ns, true, true).await;
            return;
        }
    });
}

async fn exchange_hello(
    ns: &mut NoiseStream,
    hello: DeviceHello,
) -> Result<DeviceHello, EngineError> {
    ns.send_message(0, &Message::Hello(hello)).await?;
    let mut reassembler = Reassembler::default();
    loop {
        let frame = ns.recv_frame().await?;
        if let Some(assembled) = reassembler.push(frame)? {
            let raw = NoiseStream::maybe_decompress(assembled.flags, assembled.payload)?;
            return match Message::decode_payload(assembled.msg_type, assembled.flags, &raw)? {
                Message::Hello(h) => Ok(h),
                _ => Err(EngineError::Closed),
            };
        }
    }
}

struct SessionState {
    remote_id: DeviceId,
    remote_name: String,
    reassembler: Reassembler,
    incoming_images: HashMap<u32, (ClipboardImage, BlobAssembler)>,
    /// Incoming files by stream, plus when progress was last reported.
    incoming_files: HashMap<u32, (InFile, Instant)>,
    /// Files we offered/are sending to this peer.
    outgoing: Vec<OutTransfer>,
    /// Results of off-thread SHA-256 verification of finished incoming files.
    verify_tx: mpsc::UnboundedSender<VerifyResult>,
}

/// One file being sent to this session's peer.
struct OutTransfer {
    file: SharedOutFile,
    stream: u32,
    offset: u64,
    accepted: bool,
    fin_sent: bool,
    last_progress: Instant,
}

/// Outcome of a received file, for the `FILE_DONE` reply to its sender.
#[derive(Debug)]
struct VerifyResult {
    file_id: u64,
    result: Result<(), String>,
}

/// A received transfer: download folder, content hash, sender and the sender's file id.
type ReceiptKey = (PathBuf, [u8; 32], DeviceId, u64);

/// A fully received file that is being checked, or was recently saved.
enum Receipt {
    /// Hashing and moving into place. The result goes to the newest connection that asked.
    Verifying {
        events: mpsc::UnboundedSender<EngineEvent>,
        reply: mpsc::UnboundedSender<VerifyResult>,
    },
    Saved(PathBuf),
}

/// Recently received files. If the link drops after the last byte but before `FILE_DONE`, the
/// sender offers the same file again: this stops a second connection (or an engine restarted
/// in the same process) from finishing the same partial file, or saving it twice.
static RECEIPTS: Mutex<VecDeque<(ReceiptKey, Receipt)>> = Mutex::new(VecDeque::new());
/// Saved receipts remembered for late re-offers.
const MAX_SAVED_RECEIPTS: usize = 64;

/// Answer for an offer that repeats a transfer already in [`RECEIPTS`].
enum RepeatOffer {
    New,
    /// Still being checked: the result will arrive on this connection.
    Pending,
    AlreadySaved,
}

fn check_repeat_offer(key: &ReceiptKey, ctx: &SessionCtx, st: &SessionState) -> RepeatOffer {
    let Ok(mut list) = RECEIPTS.lock() else {
        return RepeatOffer::New;
    };
    let Some(pos) = list.iter().position(|(k, _)| k == key) else {
        return RepeatOffer::New;
    };
    if let Some((_, receipt)) = list.get_mut(pos) {
        match receipt {
            Receipt::Verifying { events, reply } => {
                *events = ctx.event_tx.clone();
                *reply = st.verify_tx.clone();
                return RepeatOffer::Pending;
            }
            // Moved or deleted since: receive it again.
            Receipt::Saved(path) if path.exists() => return RepeatOffer::AlreadySaved,
            Receipt::Saved(_) => {}
        }
    }
    list.remove(pos);
    RepeatOffer::New
}

/// Check and save a fully received file (blocking), then report it.
fn finish_receipt(key: ReceiptKey, inf: InFile) {
    let (dir, _, from, file_id) = &key;
    let (from, file_id) = (*from, *file_id);
    let (name, size) = (inf.name.clone(), inf.size);
    let result = inf.finish(dir);
    let reporter = RECEIPTS.lock().ok().and_then(|mut list| {
        let pos = list.iter().position(|(k, _)| *k == key)?;
        let (key, receipt) = list.remove(pos)?;
        if let Ok(path) = &result {
            list.push_back((key, Receipt::Saved(path.clone())));
            let saved = |(_, r): &(ReceiptKey, Receipt)| matches!(r, Receipt::Saved(_));
            if list.iter().filter(|e| saved(e)).count() > MAX_SAVED_RECEIPTS {
                if let Some(oldest) = list.iter().position(saved) {
                    list.remove(oldest);
                }
            }
        }
        match receipt {
            Receipt::Verifying { events, reply } => Some((events, reply)),
            Receipt::Saved(_) => None,
        }
    });
    let Some((events, reply)) = reporter else {
        return;
    };
    let done = result.as_ref().map(|_| ()).map_err(Clone::clone);
    let _ = events.send(match result {
        Ok(path) => EngineEvent::FileReceived {
            from,
            file_id,
            name,
            path,
            size,
        },
        Err(reason) => EngineEvent::FileFailed {
            from,
            file_id,
            name,
            reason,
        },
    });
    let _ = reply.send(VerifyResult {
        file_id,
        result: done,
    });
}

/// Run one authenticated peer session to completion. Returns `true` if the session was
/// registered as the live link to that peer (i.e. it actually connected).
async fn run_peer_session(
    ctx: &SessionCtx,
    mut ns: NoiseStream,
    is_dialer: bool,
    newly_paired: bool,
) -> bool {
    let local_id = ctx.local_id();
    let remote_id = ns.session().remote_device_id();
    let remote_pk = *ns.session().remote_public_key();
    let pair_key = ns.session().pair_key();
    let peer_addr = ns
        .peer_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));

    // Exchange HELLO on stream 0.
    let remote_hello = match timeout(
        HANDSHAKE_TIMEOUT,
        exchange_hello(&mut ns, ctx.hello.clone()),
    )
    .await
    {
        Ok(Ok(h)) => h,
        _ => return false,
    };
    if remote_hello.device_id != remote_id {
        return false;
    }
    let remote_name = remote_hello.name.as_str().to_owned();

    // Update the peer table. The BLE pair key is fixed at pairing time and must survive
    // reconnects, or an off-LAN wake would use a key the other side never stored.
    let paired = {
        let Ok(mut t) = ctx.peers.lock() else {
            return false;
        };
        let existing_port = t
            .get(&remote_id)
            .and_then(|p| p.last_addr)
            .map(|a| a.port());
        let last_addr = if is_dialer {
            peer_addr
        } else {
            // An accepted socket's source port is ephemeral; keep the peer's listen port.
            SocketAddr::new(peer_addr.ip(), existing_port.unwrap_or(DEFAULT_PORT))
        };
        match t.get_mut(&remote_id) {
            Some(p) if !newly_paired => {
                p.name = remote_name.clone();
                p.platform = remote_hello.platform;
                p.last_addr = Some(last_addr);
                p.clone()
            }
            None if !newly_paired => return false,
            _ => {
                let p = PairedPeer {
                    device_id: remote_id,
                    public_key: remote_pk,
                    name: remote_name.clone(),
                    platform: remote_hello.platform,
                    pair_key,
                    last_addr: Some(last_addr),
                };
                t.insert(p.clone());
                p
            }
        }
    };
    if newly_paired {
        let _ = ctx.event_tx.send(EngineEvent::Paired(paired));
    }

    // Register as the live link, resolving simultaneous dials deterministically: both ends
    // keep the connection dialed by the smaller DeviceId.
    let (tx, mut rx) = mpsc::unbounded_channel::<PeerTxMsg>();
    let resend = ctx.last_local.lock().ok().and_then(|g| {
        g.as_ref()
            .filter(|l| l.at.elapsed() < RESEND_WINDOW)
            .map(|l| l.msg.clone())
    });
    if let Some(msg) = resend {
        let _ = tx.send(msg);
    }
    // Re-offer files that never completed for this peer (resumes from the received offset).
    let pending: Vec<SharedOutFile> = ctx
        .pending_out
        .lock()
        .ok()
        .and_then(|p| p.get(&remote_id).cloned())
        .unwrap_or_default();
    for f in pending {
        let _ = tx.send(PeerTxMsg::File(f));
    }
    let still_paired = ctx
        .peers
        .lock()
        .map(|t| t.get(&remote_id).is_some())
        .unwrap_or(false);
    if ctx.paused.load(Ordering::Relaxed) || !still_paired {
        return false;
    }

    let token = ctx.tokens.fetch_add(1, Ordering::Relaxed);
    let dialer = if is_dialer { local_id } else { remote_id };
    let preferred = local_id.min(remote_id);
    let pending_screen = Arc::new(AtomicUsize::new(0));
    let registered = ctx
        .active
        .lock()
        .map(|mut map| {
            if ctx.paused.load(Ordering::Relaxed) {
                return false;
            }
            if let Some(existing) = map.get(&remote_id) {
                if existing.dialer == preferred && dialer != preferred {
                    return false;
                }
            }
            map.insert(
                remote_id,
                ActivePeer {
                    token,
                    dialer,
                    tx,
                    pending_screen: Arc::clone(&pending_screen),
                },
            );
            true
        })
        .unwrap_or(false);
    if !registered {
        return false;
    }

    let _ = ctx
        .event_tx
        .send(EngineEvent::PeerConnected(ConnectedPeerInfo {
            device_id: remote_id,
            name: remote_name.clone(),
            platform: remote_hello.platform,
            addr: peer_addr,
            battery_percent: remote_hello.battery.map(|b| b.percent),
        }));

    // Transitive mesh membership: share our peer roster with this peer (and if newly paired,
    // immediately introduce it to every other connected peer in our mesh).
    if newly_paired {
        gossip_roster_to_all(ctx);
    } else {
        gossip_roster_to_peer(ctx, remote_id);
    }

    // Dedicated reader task: the session loop below can block on a large write while
    // inbound frames keep flowing (and a cancelled select arm never loses partial reads).
    let (mut reader, mut writer) = ns.into_split();
    let (frame_tx, mut frame_rx) = mpsc::channel::<Result<Frame, EngineError>>(INBOUND_FRAME_QUEUE);
    let reader_task = tokio::spawn(async move {
        loop {
            let res = reader.recv_frame().await;
            let failed = res.is_err();
            if frame_tx.send(res).await.is_err() || failed {
                break;
            }
        }
    });

    let (verify_tx, mut verify_rx) = mpsc::unbounded_channel::<VerifyResult>();
    let mut st = SessionState {
        remote_id,
        remote_name,
        reassembler: Reassembler::default(),
        incoming_images: HashMap::new(),
        incoming_files: HashMap::new(),
        outgoing: Vec::new(),
        verify_tx,
    };
    let mut chunk_buf = vec![0u8; MAX_PAYLOAD];
    let mut next_stream: u32 = if is_dialer { 1 } else { 2 };
    let mut ping_interval = tokio::time::interval(KEEPALIVE_INTERVAL);
    ping_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ping_interval.tick().await; // skip immediate tick
    let mut ping_nonce: u64 = 1;
    let mut last_rx = Instant::now();

    loop {
        let sending_file = st.outgoing.iter().any(|t| t.accepted && !t.fin_sent);
        // `biased`: clipboard, calls and other control traffic always go before the next file
        // chunk, so a multi-GB transfer never delays a paste or an incoming-call alert.
        tokio::select! {
            biased;
            out = rx.recv() => {
                let Some(item) = out else { break };
                let res = match item {
                    PeerTxMsg::Control(msg) => writer.send_message(0, &msg).await,
                    PeerTxMsg::Image { header, bytes } => {
                        let sid = next_stream;
                        next_stream = next_stream.wrapping_add(2);
                        match writer.send_message(sid, &Message::ClipboardImage(header)).await {
                            Ok(()) => writer.send_blob(types::CLIP_DATA, sid, &bytes).await,
                            Err(e) => Err(e),
                        }
                    }
                    PeerTxMsg::File(file) => {
                        if st.outgoing.iter().any(|t| t.file.file_id == file.file_id) {
                            Ok(()) // already offered on this connection
                        } else {
                            let sid = next_stream;
                            next_stream = next_stream.wrapping_add(2);
                            let offer = FileOffer {
                                file_id: file.file_id,
                                stream: sid,
                                name: BStr::truncated(&file.name),
                                size: file.size,
                                sha256: file.sha256,
                                mime: file.mime.as_deref().map(BStr::truncated),
                            };
                            st.outgoing.push(OutTransfer {
                                file,
                                stream: sid,
                                offset: 0,
                                accepted: false,
                                fin_sent: false,
                                last_progress: Instant::now(),
                            });
                            writer.send_message(sid, &Message::FileOffer(offer)).await
                        }
                    }
                    PeerTxMsg::ScreenFrame(frame) => {
                        pending_screen.fetch_sub(1, Ordering::Relaxed);
                        let sid = next_stream;
                        next_stream = next_stream.wrapping_add(2);
                        writer
                            .send_message(sid, &Message::ScreenFrame((*frame).clone()))
                            .await
                    }
                };
                if res.is_err() {
                    break;
                }
            }
            fr = frame_rx.recv() => {
                let frame = match fr {
                    Some(Ok(f)) => f,
                    _ => break,
                };
                last_rx = Instant::now();
                if handle_frame(ctx, &mut st, &mut writer, frame).await.is_err() {
                    break;
                }
            }
            Some(v) = verify_rx.recv() => {
                let done = FileDone {
                    file_id: v.file_id,
                    ok: v.result.is_ok(),
                    reason: v.result.as_ref().err().map(|e| BStr::truncated(e)),
                };
                if writer.send_message(0, &Message::FileDone(done)).await.is_err() {
                    break;
                }
            }
            _ = ping_interval.tick() => {
                if last_rx.elapsed() > PEER_TIMEOUT {
                    break;
                }
                let nonce = ping_nonce;
                ping_nonce = ping_nonce.wrapping_add(1);
                if writer.send_message(0, &Message::Ping(Ping { nonce })).await.is_err() {
                    break;
                }
            }
            _ = std::future::ready(()), if sending_file => {
                if send_next_file_chunk(ctx, &mut st, &mut writer, &mut chunk_buf).await.is_err() {
                    break;
                }
            }
        }
    }
    reader_task.abort();

    let still_active = ctx
        .active
        .lock()
        .map(|mut m| {
            if m.get(&remote_id).map(|p| p.token) == Some(token) {
                m.remove(&remote_id);
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    if still_active {
        let _ = ctx.event_tx.send(EngineEvent::PeerDisconnected(remote_id));
        let _ = ctx
            .internal_tx
            .send(Internal::SessionEnded { peer: remote_id });
    }
    true
}

/// Send the next ≤ 64 KiB chunk of the first accepted outgoing file.
async fn send_next_file_chunk(
    ctx: &SessionCtx,
    st: &mut SessionState,
    writer: &mut NoiseWriter,
    buf: &mut [u8],
) -> Result<(), EngineError> {
    let remote_id = st.remote_id;
    let Some(t) = st.outgoing.iter_mut().find(|t| t.accepted && !t.fin_sent) else {
        return Ok(());
    };
    let remaining = t.file.size.saturating_sub(t.offset);
    let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
    let n = if want == 0 {
        0
    } else {
        match t.file.read_at(&mut buf[..want], t.offset) {
            Ok(n) if n > 0 => n,
            res => {
                // Source vanished or shrank: cancel this stream, report, forget it.
                let reason = match res {
                    Err(e) => format!("read failed: {e}"),
                    Ok(_) => "file changed while sending".into(),
                };
                let (file_id, name, stream) = (t.file.file_id, t.file.name.clone(), t.stream);
                st.outgoing.retain(|x| x.file.file_id != file_id);
                forget_pending(ctx, remote_id, file_id);
                let _ = ctx.event_tx.send(EngineEvent::FileSent {
                    to: remote_id,
                    file_id,
                    name,
                    ok: false,
                    reason: Some(reason),
                });
                return writer
                    .send_chunk(types::FILE_DATA, stream, Flags::CANCEL, Vec::new())
                    .await;
            }
        }
    };
    t.offset += n as u64;
    let last = t.offset >= t.file.size;
    let flags = if last { Flags::FIN } else { Flags::MORE };
    if last {
        t.fin_sent = true;
    }
    if last || t.last_progress.elapsed() >= PROGRESS_INTERVAL {
        t.last_progress = Instant::now();
        let _ = ctx.event_tx.send(EngineEvent::FileProgress {
            peer: remote_id,
            file_id: t.file.file_id,
            name: t.file.name.clone(),
            done: t.offset,
            total: t.file.size,
            incoming: false,
        });
    }
    let stream = t.stream;
    writer
        .send_chunk(types::FILE_DATA, stream, flags, buf[..n].to_vec())
        .await
}

fn forget_pending(ctx: &SessionCtx, peer: DeviceId, file_id: u64) {
    if let Ok(mut p) = ctx.pending_out.lock() {
        if let Some(q) = p.get_mut(&peer) {
            q.retain(|f| f.file_id != file_id);
            if q.is_empty() {
                p.remove(&peer);
            }
        }
    }
}

async fn handle_frame(
    ctx: &SessionCtx,
    st: &mut SessionState,
    writer: &mut NoiseWriter,
    frame: Frame,
) -> Result<(), EngineError> {
    let Some(assembled) = st.reassembler.push(frame)? else {
        return Ok(());
    };
    let remote_id = st.remote_id;
    if assembled.msg_type == types::CLIP_DATA {
        let fin = assembled.flags.contains(Flags::FIN);
        if let Some((hdr, mut asm)) = st.incoming_images.remove(&assembled.stream) {
            match asm.push(&assembled.payload, fin) {
                Ok(Some(bytes)) => {
                    let accept = ctx
                        .dedupe
                        .lock()
                        .map(|mut d| d.accept_remote(&hdr.meta, &[hdr.sha256, hdr.original_sha256]))
                        .unwrap_or(true);
                    if accept {
                        let _ = ctx.event_tx.send(EngineEvent::ClipImageReceived {
                            from: remote_id,
                            from_name: st.remote_name.clone(),
                            meta: hdr.meta,
                            format: hdr.format,
                            width: hdr.width,
                            height: hdr.height,
                            bytes,
                            sha256: hdr.sha256,
                            original_sha256: hdr.original_sha256,
                        });
                    }
                }
                Ok(None) => {
                    st.incoming_images.insert(assembled.stream, (hdr, asm));
                }
                Err(_) => {} // drop corrupt/overflowed image stream
            }
        }
        return Ok(());
    }
    if assembled.msg_type == types::FILE_DATA {
        handle_file_chunk(
            ctx,
            st,
            writer,
            assembled.stream,
            assembled.flags,
            &assembled.payload,
        )
        .await?;
        return Ok(());
    }

    let raw = NoiseStream::maybe_decompress(assembled.flags, assembled.payload)?;
    match Message::decode_payload(assembled.msg_type, assembled.flags, &raw) {
        Ok(Message::Ping(p)) => {
            writer
                .send_message(0, &Message::Pong(Pong { nonce: p.nonce }))
                .await?;
        }
        Ok(Message::Pong(_)) => {}
        Ok(Message::ClipboardText(ct)) => {
            let h = sha256(ct.text.as_bytes());
            let accept = ctx
                .dedupe
                .lock()
                .map(|mut d| d.accept_remote(&ct.meta, &[h]))
                .unwrap_or(true);
            if accept {
                let _ = ctx.event_tx.send(EngineEvent::ClipTextReceived {
                    from: remote_id,
                    from_name: st.remote_name.clone(),
                    meta: ct.meta,
                    text: ct.text.into_string(),
                });
            }
        }
        Ok(Message::ClipboardImage(hdr)) => {
            if st.incoming_images.len() < MAX_INCOMING_IMAGES {
                if let Ok(asm) = BlobAssembler::new(hdr.size, hdr.sha256) {
                    st.incoming_images.insert(assembled.stream, (hdr, asm));
                }
            }
        }
        Ok(Message::CallEvent(event)) => {
            let _ = ctx.event_tx.send(EngineEvent::CallEventReceived {
                from: remote_id,
                event,
            });
        }
        Ok(Message::CallCommand(cmd)) => {
            let _ = ctx.event_tx.send(EngineEvent::CallCommandReceived {
                from: remote_id,
                cmd,
            });
        }
        Ok(Message::DialCommand(cmd)) => {
            let _ = ctx.event_tx.send(EngineEvent::DialReceived {
                from: remote_id,
                cmd,
            });
        }
        Ok(Message::ContactsReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::ContactsReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::ContactsResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::ContactsRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::CallLogReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::CallLogReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::CallLogResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::CallLogRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::CallAudioStatus(status)) => {
            let _ = ctx.event_tx.send(EngineEvent::CallAudioStatusReceived {
                from: remote_id,
                status,
            });
        }
        Ok(Message::FsListReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::FsListReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::FsListResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::FsListRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::FsGet(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::FsGetReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::FsThumbReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::FsThumbReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::FsThumbResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::FsThumbRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::SmsThreadsReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsThreadsReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::SmsThreadsResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsThreadsRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::SmsMsgsReq(req)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsMsgsReqReceived {
                from: remote_id,
                req,
            });
        }
        Ok(Message::SmsMsgsResp(resp)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsMsgsRespReceived {
                from: remote_id,
                resp,
            });
        }
        Ok(Message::SmsEvent(event)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsEventReceived {
                from: remote_id,
                event,
            });
        }
        Ok(Message::SmsSendCommand(cmd)) => {
            let _ = ctx.event_tx.send(EngineEvent::SmsSendReceived {
                from: remote_id,
                cmd,
            });
        }
        Ok(Message::NotifPost(notif)) => {
            let _ = ctx.event_tx.send(EngineEvent::NotifReceived {
                from: remote_id,
                notif,
            });
        }
        Ok(Message::NotifRemoved(rem)) => {
            let _ = ctx.event_tx.send(EngineEvent::NotifRemovedReceived {
                from: remote_id,
                key: rem.key.into_string(),
            });
        }
        Ok(Message::NotifIcon(icon)) => {
            let _ = ctx.event_tx.send(EngineEvent::NotifIconReceived {
                from: remote_id,
                icon,
            });
        }
        Ok(Message::NotifAction(action)) => {
            let _ = ctx.event_tx.send(EngineEvent::NotifActionReceived {
                from: remote_id,
                action,
            });
        }
        Ok(Message::ScreenControl(ctl)) => {
            let _ = ctx.event_tx.send(EngineEvent::ScreenControlReceived {
                from: remote_id,
                ctl,
            });
        }
        Ok(Message::ScreenFrame(frame)) => {
            let _ = ctx.event_tx.send(EngineEvent::ScreenFrameReceived {
                from: remote_id,
                frame,
            });
        }
        Ok(Message::PeerRoster(roster)) => {
            handle_peer_roster(ctx, remote_id, roster);
        }
        Ok(Message::HotspotWakeCommand(cmd)) => {
            let _ = ctx.event_tx.send(EngineEvent::HotspotCmdReceived {
                from: remote_id,
                cmd,
            });
        }
        Ok(Message::HotspotInfo(info)) => {
            let _ = ctx.event_tx.send(EngineEvent::HotspotInfoReceived {
                from: remote_id,
                info,
            });
        }
        Ok(Message::FileOffer(offer)) => handle_file_offer(ctx, st, writer, offer).await?,
        Ok(Message::FileAccept(acc)) => {
            if let Some(t) = st
                .outgoing
                .iter_mut()
                .find(|t| t.file.file_id == acc.file_id)
            {
                t.accepted = true;
                t.offset = acc.resume_offset.min(t.file.size);
            }
        }
        Ok(Message::FileDone(done)) => {
            if let Some(pos) = st
                .outgoing
                .iter()
                .position(|t| t.file.file_id == done.file_id)
            {
                let t = st.outgoing.remove(pos);
                forget_pending(ctx, remote_id, done.file_id);
                let _ = ctx.event_tx.send(EngineEvent::FileSent {
                    to: remote_id,
                    file_id: done.file_id,
                    name: t.file.name.clone(),
                    ok: done.ok,
                    reason: done.reason.map(|r| r.into_string()),
                });
            }
        }
        Ok(Message::Ring(r)) => {
            let _ = ctx.event_tx.send(EngineEvent::RingReceived {
                from: remote_id,
                start: r.start,
            });
        }
        Ok(_) => {}
        Err(meshlink_proto::ProtoError::UnknownType { optional: true, .. }) => {
            // AGENTS.md §3.4: silently ignore unknown OPTIONAL types.
        }
        Err(meshlink_proto::ProtoError::UnknownType {
            ty,
            optional: false,
        }) => {
            let err = Message::Error(ErrorMsg {
                code: ErrorCode::UnknownType,
                ref_seq: Some(assembled.seq),
                ref_id: None,
                message: Some(BStr::truncated(&format!("unknown type {ty:#04x}"))),
            });
            writer.send_message(0, &err).await?;
        }
        Err(e) => return Err(EngineError::Proto(e)),
    }
    Ok(())
}

async fn handle_file_offer(
    ctx: &SessionCtx,
    st: &mut SessionState,
    writer: &mut NoiseWriter,
    offer: FileOffer,
) -> Result<(), EngineError> {
    let refuse = |reason: &str| FileDone {
        file_id: offer.file_id,
        ok: false,
        reason: Some(BStr::truncated(reason)),
    };
    let dir = ctx.download_dir.lock().ok().and_then(|d| d.clone());
    let Some(dir) = dir else {
        return writer
            .send_message(
                0,
                &Message::FileDone(refuse("receiving files is not set up")),
            )
            .await;
    };
    if offer.size > MAX_FILE_SIZE {
        return writer
            .send_message(0, &Message::FileDone(refuse("file too large")))
            .await;
    }
    if st.incoming_files.len() >= MAX_INCOMING_FILES {
        return writer
            .send_message(0, &Message::FileDone(refuse("too many transfers")))
            .await;
    }
    let key = (dir.clone(), offer.sha256, st.remote_id, offer.file_id);
    match check_repeat_offer(&key, ctx, st) {
        RepeatOffer::New => {}
        RepeatOffer::Pending => return Ok(()),
        RepeatOffer::AlreadySaved => {
            let done = FileDone {
                file_id: offer.file_id,
                ok: true,
                reason: None,
            };
            return writer.send_message(0, &Message::FileDone(done)).await;
        }
    }
    let opened = InFile::open(
        &dir,
        offer.file_id,
        offer.name.as_str(),
        offer.size,
        offer.sha256,
    );
    let inf = match opened {
        Ok(f) => f,
        Err(e) => {
            return writer
                .send_message(0, &Message::FileDone(refuse(&format!("cannot save: {e}"))))
                .await;
        }
    };
    let accept = FileAccept {
        file_id: offer.file_id,
        resume_offset: inf.written,
    };
    let _ = ctx.event_tx.send(EngineEvent::FileIncoming {
        from: st.remote_id,
        file_id: offer.file_id,
        name: inf.name.clone(),
        size: offer.size,
    });
    st.incoming_files
        .insert(offer.stream, (inf, Instant::now()));
    writer.send_message(0, &Message::FileAccept(accept)).await
}

async fn handle_file_chunk(
    ctx: &SessionCtx,
    st: &mut SessionState,
    writer: &mut NoiseWriter,
    stream: u32,
    flags: Flags,
    payload: &[u8],
) -> Result<(), EngineError> {
    let remote_id = st.remote_id;
    if flags.contains(Flags::CANCEL) {
        if let Some((inf, _)) = st.incoming_files.remove(&stream) {
            let _ = ctx.event_tx.send(EngineEvent::FileFailed {
                from: remote_id,
                file_id: inf.file_id,
                name: inf.name,
                reason: "cancelled by sender".into(),
            });
        }
        return Ok(());
    }
    let Some((inf, last_progress)) = st.incoming_files.get_mut(&stream) else {
        return Ok(()); // unknown stream (e.g. offer refused): ignore
    };
    if let Err(e) = inf.write_chunk(payload) {
        if let Some((inf, _)) = st.incoming_files.remove(&stream) {
            let reason = format!("write failed: {e}");
            let _ = ctx.event_tx.send(EngineEvent::FileFailed {
                from: remote_id,
                file_id: inf.file_id,
                name: inf.name.clone(),
                reason: reason.clone(),
            });
            let done = FileDone {
                file_id: inf.file_id,
                ok: false,
                reason: Some(BStr::truncated(&reason)),
            };
            writer.send_message(0, &Message::FileDone(done)).await?;
        }
        return Ok(());
    }
    let fin = flags.contains(Flags::FIN);
    if fin || last_progress.elapsed() >= PROGRESS_INTERVAL {
        *last_progress = Instant::now();
        let _ = ctx.event_tx.send(EngineEvent::FileProgress {
            peer: remote_id,
            file_id: inf.file_id,
            name: inf.name.clone(),
            done: inf.written,
            total: inf.size,
            incoming: true,
        });
    }
    if fin {
        if let Some((inf, _)) = st.incoming_files.remove(&stream) {
            let key = (inf.dir(), inf.sha256, remote_id, inf.file_id);
            if let Ok(mut list) = RECEIPTS.lock() {
                list.retain(|(k, _)| *k != key);
                let receipt = Receipt::Verifying {
                    events: ctx.event_tx.clone(),
                    reply: st.verify_tx.clone(),
                };
                list.push_back((key.clone(), receipt));
            }
            // Hash + rename on a blocking thread: never stall the async thread on disk I/O.
            tokio::task::spawn_blocking(move || finish_receipt(key, inf));
        }
    }
    Ok(())
}

fn broadcast(active: &ActiveMap, msg: PeerTxMsg) {
    let senders: Vec<_> = active
        .lock()
        .map(|m| m.values().map(|p| p.tx.clone()).collect())
        .unwrap_or_default();
    for tx in senders {
        let _ = tx.send(msg.clone());
    }
}

fn broadcast_screen_frame(active: &ActiveMap, frame: ScreenFrame) {
    let peers: Vec<_> = active
        .lock()
        .map(|m| {
            m.values()
                .map(|p| (p.tx.clone(), Arc::clone(&p.pending_screen)))
                .collect()
        })
        .unwrap_or_default();
    if peers.is_empty() {
        return;
    }
    let shared = Arc::new(frame);
    for (tx, pending) in peers {
        // Drop-if-congested: at most 2 screen frames in flight per peer so latency stays low
        // and memory cannot grow unbounded on a slow Wi-Fi link.
        if pending.load(Ordering::Relaxed) < 2 {
            pending.fetch_add(1, Ordering::Relaxed);
            if tx
                .send(PeerTxMsg::ScreenFrame(Arc::clone(&shared)))
                .is_err()
            {
                pending.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}

fn send_to(active: &ActiveMap, to: DeviceId, msg: PeerTxMsg) {
    if let Ok(map) = active.lock() {
        if let Some(p) = map.get(&to) {
            let _ = p.tx.send(msg);
        }
    }
}

/// Derive a symmetric 32-byte pairwise BLE wake key when introducing peers `a` and `b`.
fn derive_intro_pair_key(
    a_id: DeviceId,
    a_key: &[u8; 32],
    b_id: DeviceId,
    b_key: &[u8; 32],
) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let (lo_id, lo_k, hi_id, hi_k) = if a_id < b_id {
        (a_id, a_key, b_id, b_key)
    } else {
        (b_id, b_key, a_id, a_key)
    };
    let mut h = Sha256::new();
    h.update(b"meshlink-intro-pair-v1");
    h.update(lo_id.0);
    h.update(hi_id.0);
    h.update(lo_k);
    h.update(hi_k);
    h.finalize().into()
}

/// Build and send a personalized `PEER_ROSTER` to `recipient` containing every other trusted peer.
fn gossip_roster_to_peer(ctx: &SessionCtx, recipient: DeviceId) {
    let entries: Vec<PeerRosterEntry> = {
        let Ok(table) = ctx.peers.lock() else {
            return;
        };
        let Some(rec_peer) = table.get(&recipient) else {
            return;
        };
        let rec_key = rec_peer.pair_key;
        table
            .iter()
            .filter(|p| p.device_id != recipient && p.device_id != ctx.local_id())
            .take(32)
            .map(|p| PeerRosterEntry {
                device_id: p.device_id,
                public_key: p.public_key,
                name: BStr::truncated(&p.name),
                platform: p.platform,
                pair_key: derive_intro_pair_key(recipient, &rec_key, p.device_id, &p.pair_key),
                last_addr: p.last_addr.map(|a| BStr::truncated(&a.to_string())),
            })
            .collect()
    };
    let Ok(bvec) = BVec::new(entries) else {
        return;
    };
    let roster = PeerRoster {
        my_listen_port: ctx.listen_port,
        peers: bvec,
    };
    send_to(
        &ctx.active,
        recipient,
        PeerTxMsg::Control(Message::PeerRoster(roster)),
    );
}

/// Send an updated `PEER_ROSTER` to every currently connected peer.
fn gossip_roster_to_all(ctx: &SessionCtx) {
    let ids: Vec<DeviceId> = ctx
        .active
        .lock()
        .map(|m| m.keys().copied().collect())
        .unwrap_or_default();
    for id in ids {
        gossip_roster_to_peer(ctx, id);
    }
}

/// True if `ip` is a local LAN / link-local address allowed by AGENTS.md §2 (loopback is
/// permitted only in unit tests).
fn is_allowed_mesh_ip(ip: IpAddr) -> bool {
    #[cfg(test)]
    if ip.is_loopback() {
        return true;
    }
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            // Unique Local (fc00::/7) or link-local (fe80::/10).
            (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

/// Process a `PEER_ROSTER` from a trusted connected peer: adopt any unknown mesh members,
/// update stale addresses, persist via `EngineEvent::Paired`, dial immediately, and propagate
/// once if anything changed.
fn handle_peer_roster(ctx: &SessionCtx, from: DeviceId, roster: PeerRoster) {
    const MAX_PEERS: usize = 64;
    let local_id = ctx.local_id();
    let mut newly_learned = Vec::new();
    let mut dial_candidates = Vec::new();
    let mut port_updated = false;
    // Snapshot connected IDs before locking `ctx.peers` so we never nest mutex locks.
    let connected_ids: HashSet<DeviceId> = ctx
        .active
        .lock()
        .map(|m| m.keys().copied().collect())
        .unwrap_or_default();

    if let Ok(mut table) = ctx.peers.lock() {
        // Record the sender's true listening port (even if it dialed us from an ephemeral port).
        if roster.my_listen_port != 0 {
            if let Some(sender) = table.get_mut(&from) {
                if let Some(addr) = sender.last_addr {
                    if addr.port() != roster.my_listen_port {
                        sender.last_addr = Some(SocketAddr::new(addr.ip(), roster.my_listen_port));
                        port_updated = true;
                    }
                }
            }
        }

        for entry in roster.peers.into_vec() {
            if entry.device_id == local_id || entry.device_id == from {
                continue;
            }
            // Cryptographic binding check: DeviceId must match SHA-256(public_key)[..16].
            if DeviceId::from_public_key(&entry.public_key) != entry.device_id {
                continue;
            }
            let hinted_addr = entry
                .last_addr
                .as_ref()
                .and_then(|s| s.as_str().parse::<SocketAddr>().ok())
                .filter(|a| a.port() != 0 && is_allowed_mesh_ip(a.ip()));

            if let Some(existing) = table.get_mut(&entry.device_id) {
                if !connected_ids.contains(&entry.device_id) {
                    if let Some(addr) = hinted_addr {
                        if existing.last_addr != Some(addr) {
                            existing.last_addr = Some(addr);
                            dial_candidates.push(entry.device_id);
                        }
                    }
                }
            } else if table.len() < MAX_PEERS {
                let peer = PairedPeer {
                    device_id: entry.device_id,
                    public_key: entry.public_key,
                    name: entry.name.into_string(),
                    platform: entry.platform,
                    pair_key: entry.pair_key,
                    last_addr: hinted_addr,
                };
                table.insert(peer.clone());
                newly_learned.push(peer);
                dial_candidates.push(entry.device_id);
            }
        }
    }

    for peer in &newly_learned {
        let _ = ctx.event_tx.send(EngineEvent::Paired(peer.clone()));
    }
    if !dial_candidates.is_empty() {
        let _ = ctx.internal_tx.send(Internal::PeersGossiped {
            peers: dial_candidates,
        });
    }
    if !newly_learned.is_empty() || port_updated {
        gossip_roster_to_all(ctx);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_png(w: u32, h: u32) -> Vec<u8> {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for b in &mut rgba {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        out
    }

    #[tokio::test(flavor = "current_thread")]
    async fn end_to_end_qr_pairing_text_and_chunked_image_clipboard() {
        let id_a = IdentityKeyPair::generate().unwrap();
        let id_b = IdentityKeyPair::generate().unwrap();

        let mut cfg_a = EngineConfig::desktop(id_a, "MacBook".into(), Platform::MacOs);
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut cfg_b = EngineConfig::desktop(id_b, "Win11".into(), Platform::Windows);
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

        let (eng_a, handle_a, mut ev_a) = MeshEngine::new(cfg_a);
        let (eng_b, handle_b, mut ev_b) = MeshEngine::new(cfg_b);

        let task_a = tokio::spawn(async move { eng_a.run().await });
        let task_b = tokio::spawn(async move { eng_b.run().await });

        let addr_a = match ev_a.recv().await.unwrap() {
            EngineEvent::Listening(a) => a,
            other => panic!("expected Listening, got {other:?}"),
        };
        let _addr_b = match ev_b.recv().await.unwrap() {
            EngineEvent::Listening(a) => a,
            other => panic!("expected Listening, got {other:?}"),
        };

        // Node A generates a QR pairing URI; Node B scans and connects via XXpsk3.
        let uri = handle_a.start_qr_pairing(vec![addr_a]).unwrap();
        let parsed = PairingUri::parse(&uri.to_uri()).unwrap();
        handle_b.send(EngineCommand::PairWithUri(parsed));

        // Wait for both sides to emit Paired + PeerConnected.
        let mut a_connected = false;
        let mut b_connected = false;
        while !a_connected || !b_connected {
            tokio::select! {
                Some(ev) = ev_a.recv(), if !a_connected => {
                    if matches!(ev, EngineEvent::PeerConnected(_)) {
                        a_connected = true;
                    }
                }
                Some(ev) = ev_b.recv(), if !b_connected => {
                    if matches!(ev, EngineEvent::PeerConnected(_)) {
                        b_connected = true;
                    }
                }
            }
        }

        // Send a text clipboard item from A → B.
        handle_a.send(EngineCommand::SendClipText("Hello from MacBook!".into()));
        let got_text = loop {
            if let Some(EngineEvent::ClipTextReceived { text, .. }) = ev_b.recv().await {
                break text;
            }
        };
        assert_eq!(got_text, "Hello from MacBook!");
        // Loop-prevention: B must suppress the echo when its OS clipboard listener fires.
        assert!(handle_b.should_suppress_local_clip(&sha256(b"Hello from MacBook!")));

        // Send a > 100 KB PNG image (spans multiple 65 KB frames) from B → A.
        let png = make_png(256, 256);
        assert!(png.len() > 65_503, "image must span multiple frames");
        handle_b.send(EngineCommand::SendClipImage {
            format: ImageFormat::Png,
            bytes: png.clone(),
        });
        let (got_bytes, got_w, got_h) = loop {
            if let Some(EngineEvent::ClipImageReceived {
                bytes,
                width,
                height,
                ..
            }) = ev_a.recv().await
            {
                break (bytes, width, height);
            }
        };
        assert_eq!((got_w, got_h), (256, 256));
        assert_eq!(got_bytes, png);

        handle_a.send(EngineCommand::Shutdown);
        handle_b.send(EngineCommand::Shutdown);
        task_a.await.unwrap().unwrap();
        task_b.await.unwrap().unwrap();
    }

    async fn wait_for<F: FnMut(&EngineEvent) -> bool>(
        rx: &mut mpsc::UnboundedReceiver<EngineEvent>,
        mut pred: F,
    ) -> EngineEvent {
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let ev = rx.recv().await.expect("engine event channel closed");
                if pred(&ev) {
                    return ev;
                }
            }
        })
        .await
        .expect("timed out waiting for engine event")
    }

    /// Throughput of the encrypted file path on localhost (run with `--release --ignored`).
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "256 MiB loopback benchmark, run explicitly in release mode"]
    async fn file_transfer_throughput() {
        let base = std::env::temp_dir().join(format!("meshlink-tp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let src = base.join("blob.bin");
        let size = 256 * 1024 * 1024usize;
        std::fs::write(&src, vec![0x5au8; size]).unwrap();
        let mut cfg_a = EngineConfig::desktop(
            IdentityKeyPair::generate().unwrap(),
            "A".into(),
            Platform::MacOs,
        );
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut cfg_b = EngineConfig::desktop(
            IdentityKeyPair::generate().unwrap(),
            "B".into(),
            Platform::Windows,
        );
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let (eng_a, ha, mut ea) = MeshEngine::new(cfg_a);
        let (eng_b, hb, mut eb) = MeshEngine::new(cfg_b);
        hb.set_download_dir(base.join("dl"));
        let ta = tokio::spawn(async move { eng_a.run().await });
        let tb = tokio::spawn(async move { eng_b.run().await });
        let EngineEvent::Listening(addr) =
            wait_for(&mut ea, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        hb.send(EngineCommand::PairWithUri(
            ha.start_qr_pairing(vec![addr]).unwrap(),
        ));
        let _ = wait_for(&mut ea, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut eb, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let t0 = Instant::now();
        ha.send(EngineCommand::SendFile {
            to: None,
            path: src,
        });
        let _ = wait_for(&mut eb, |e| matches!(e, EngineEvent::FileReceived { .. })).await;
        let secs = t0.elapsed().as_secs_f64();
        eprintln!(
            "256 MiB in {secs:.2} s = {:.0} MB/s (incl. sender hash + receiver verify)",
            256.0 / secs
        );
        ha.send(EngineCommand::Shutdown);
        hb.send(EngineCommand::Shutdown);
        let _ = ta.await;
        let _ = tb.await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Shared-file browsing over a real session: list, preview, refuse, then fetch one file.
    #[tokio::test(flavor = "current_thread")]
    async fn shared_files_list_preview_and_download() {
        let base = std::env::temp_dir().join(format!("meshlink-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let src = base.join("photo.jpg");
        std::fs::write(&src, b"picture bytes").unwrap();
        let mut cfg_a = EngineConfig::desktop(
            IdentityKeyPair::generate().unwrap(),
            "A".into(),
            Platform::MacOs,
        );
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut cfg_b = cfg_a.clone();
        cfg_b.identity = IdentityKeyPair::generate().unwrap();
        let (id_a, id_b) = (cfg_a.identity.device_id(), cfg_b.identity.device_id());
        let (eng_a, ha, mut ea) = MeshEngine::new(cfg_a);
        let (eng_b, hb, mut eb) = MeshEngine::new(cfg_b);
        hb.set_download_dir(base.join("dl"));
        let ta = tokio::spawn(async move { eng_a.run().await });
        let tb = tokio::spawn(async move { eng_b.run().await });
        let EngineEvent::Listening(addr) =
            wait_for(&mut ea, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        hb.send(EngineCommand::PairWithUri(
            ha.start_qr_pairing(vec![addr]).unwrap(),
        ));
        let _ = wait_for(&mut ea, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut eb, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        // A full page of long paths is larger than one frame and must be reassembled.
        let sent = FsListResp {
            request_id: 7,
            entries: BVec::new(
                (0..100u64)
                    .map(|i| meshlink_proto::msg::FsEntry {
                        path: BStr::truncated(&format!("{i:03}{}", "p".repeat(1000))),
                        name: BStr::truncated(&"n".repeat(200)),
                        is_dir: false,
                        size: i,
                        modified_unix_ms: 1,
                        has_thumb: true,
                    })
                    .collect(),
            )
            .unwrap(),
            more: true,
            error: None,
        };
        hb.send(EngineCommand::RequestFsList {
            to: id_a,
            req: FsListReq {
                request_id: 7,
                path: BStr::truncated("photos"),
                offset: 0,
                limit: 100,
            },
        });
        let ev = wait_for(&mut ea, |e| {
            matches!(e, EngineEvent::FsListReqReceived { .. })
        })
        .await;
        assert!(matches!(ev, EngineEvent::FsListReqReceived { from, req }
            if from == id_b && req.request_id == 7 && req.path.as_str() == "photos"));
        ha.send(EngineCommand::SendFsListResp {
            to: id_b,
            resp: sent.clone(),
        });
        let ev = wait_for(&mut eb, |e| {
            matches!(e, EngineEvent::FsListRespReceived { .. })
        })
        .await;
        assert!(
            matches!(ev, EngineEvent::FsListRespReceived { from, resp } if from == id_a && resp == sent)
        );

        hb.send(EngineCommand::RequestFsThumb {
            to: id_a,
            req: FsThumbReq {
                path: BStr::truncated("img:1"),
            },
        });
        let _ = wait_for(&mut ea, |e| {
            matches!(e, EngineEvent::FsThumbReqReceived { .. })
        })
        .await;
        ha.send(EngineCommand::SendFsThumb {
            to: id_b,
            resp: FsThumbResp {
                path: BStr::truncated("img:1"),
                png: meshlink_proto::BBytes::new(vec![9; 48 * 1024]).unwrap(),
            },
        });
        let ev = wait_for(&mut eb, |e| {
            matches!(e, EngineEvent::FsThumbRespReceived { .. })
        })
        .await;
        assert!(
            matches!(ev, EngineEvent::FsThumbRespReceived { resp, .. } if resp.png.len() == 48 * 1024)
        );

        hb.send(EngineCommand::RequestFsFile {
            to: id_a,
            req: FsGet {
                request_id: 8,
                path: BStr::truncated("img:1"),
            },
        });
        let _ = wait_for(&mut ea, |e| matches!(e, EngineEvent::FsGetReceived { .. })).await;
        ha.send(EngineCommand::SendFile {
            to: Some(id_b),
            path: src,
        });
        let _ = wait_for(&mut eb, |e| matches!(e, EngineEvent::FileReceived { .. })).await;
        assert_eq!(
            std::fs::read(base.join("dl/photo.jpg")).unwrap(),
            b"picture bytes"
        );
        ha.send(EngineCommand::Shutdown);
        hb.send(EngineCommand::Shutdown);
        let _ = ta.await;
        let _ = tb.await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A large file survives the receiver dying mid-transfer: it reconnects, the sender
    /// re-offers, the receiver resumes from its partial file and the SHA-256 verifies.
    #[tokio::test(flavor = "current_thread")]
    async fn file_transfer_resumes_after_receiver_restart() {
        restart_receiver_at(2 * 1024 * 1024).await;
    }

    /// Regression: the link drops after the last byte, while the file is still being checked.
    /// It must be saved and reported once, and the sender must see success.
    #[tokio::test(flavor = "current_thread")]
    async fn file_is_saved_once_when_link_drops_before_confirmation() {
        restart_receiver_at(24 * 1024 * 1024).await;
    }

    /// Send a 24 MiB file and restart the receiving engine once `cut_at` bytes have arrived.
    async fn restart_receiver_at(cut_at: u64) {
        let base =
            std::env::temp_dir().join(format!("meshlink-ft-{cut_at}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let dl_dir = base.join("dl");
        std::fs::create_dir_all(&src_dir).unwrap();
        let data: Vec<u8> = (0..24 * 1024 * 1024u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let src = src_dir.join("big video.mp4");
        std::fs::write(&src, &data).unwrap();

        let id_a = IdentityKeyPair::generate().unwrap();
        let id_b = IdentityKeyPair::generate().unwrap();
        let mut cfg_a = EngineConfig::desktop(id_a, "Mac".into(), Platform::MacOs);
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut cfg_b = EngineConfig::desktop(id_b, "Phone".into(), Platform::AndroidPhone);
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

        let (eng_a, handle_a, mut ev_a) = MeshEngine::new(cfg_a);
        let (eng_b, handle_b, mut ev_b) = MeshEngine::new(cfg_b.clone());
        handle_b.set_download_dir(dl_dir.clone());
        let task_a = tokio::spawn(async move { eng_a.run().await });
        let task_b = tokio::spawn(async move { eng_b.run().await });
        let EngineEvent::Listening(addr_a) =
            wait_for(&mut ev_a, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::Listening(_))).await;
        handle_b.send(EngineCommand::PairWithUri(
            handle_a.start_qr_pairing(vec![addr_a]).unwrap(),
        ));
        let EngineEvent::PeerConnected(b_info) =
            wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await
        else {
            unreachable!()
        };
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        handle_a.send(EngineCommand::SendFile {
            to: Some(b_info.device_id),
            path: src.clone(),
        });
        // Let some data land, then kill the receiver mid-transfer.
        let _ = wait_for(&mut ev_b, |e| {
            matches!(e, EngineEvent::FileProgress { incoming: true, done, .. } if *done >= cut_at)
        })
        .await;
        let saved_peers = handle_b.paired_peers();
        handle_b.send(EngineCommand::Shutdown);
        task_b.await.unwrap().unwrap();

        let mut cfg_b2 = cfg_b;
        cfg_b2.peers = saved_peers;
        let (eng_b2, handle_b2, mut ev_b2) = MeshEngine::new(cfg_b2);
        handle_b2.set_download_dir(dl_dir.clone());
        let task_b2 = tokio::spawn(async move { eng_b2.run().await });

        let sent = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::FileSent { .. })).await;
        assert!(
            matches!(sent, EngineEvent::FileSent { ok: true, .. }),
            "{sent:?}"
        );
        // Progress after the restart continues where the first engine stopped.
        let mut received = 0;
        while let Ok(ev) = ev_b2.try_recv() {
            match ev {
                EngineEvent::FileProgress { done, .. } => {
                    assert!(done > cut_at, "resumed instead of restarting ({done})");
                }
                EngineEvent::FileReceived { path, name, .. } => {
                    assert_eq!(name, "big video.mp4");
                    assert_eq!(std::fs::read(&path).unwrap(), data);
                    received += 1;
                }
                EngineEvent::FileFailed { reason, .. } => panic!("transfer failed: {reason}"),
                _ => {}
            }
        }
        while let Ok(ev) = ev_b.try_recv() {
            received += usize::from(matches!(ev, EngineEvent::FileReceived { .. }));
        }
        assert_eq!(received, 1, "reported exactly once");
        let saved: Vec<_> = std::fs::read_dir(&dl_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .collect();
        assert_eq!(saved.len(), 1, "saved exactly once");
        assert_eq!(std::fs::read(saved[0].path()).unwrap(), data);

        handle_a.send(EngineCommand::Shutdown);
        handle_b2.send(EngineCommand::Shutdown);
        task_a.await.unwrap().unwrap();
        task_b2.await.unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Regression: a node whose engine restarts (e.g. Android service reinstall) must reconnect
    /// on its own and its first copy must be accepted even though the peer has a higher clock.
    #[tokio::test(flavor = "current_thread")]
    async fn restarted_peer_reconnects_and_its_clips_are_accepted() {
        let id_a = IdentityKeyPair::generate().unwrap();
        let id_b = IdentityKeyPair::generate().unwrap();

        let mut cfg_a = EngineConfig::desktop(id_a, "MacBook".into(), Platform::MacOs);
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let mut cfg_b = EngineConfig::desktop(id_b.clone(), "Tab".into(), Platform::AndroidTablet);
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

        let (eng_a, handle_a, mut ev_a) = MeshEngine::new(cfg_a);
        let (eng_b, handle_b, mut ev_b) = MeshEngine::new(cfg_b.clone());
        let task_a = tokio::spawn(async move { eng_a.run().await });
        let task_b = tokio::spawn(async move { eng_b.run().await });

        let EngineEvent::Listening(addr_a) =
            wait_for(&mut ev_a, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::Listening(_))).await;
        let uri = handle_a.start_qr_pairing(vec![addr_a]).unwrap();
        handle_b.send(EngineCommand::PairWithUri(uri));
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        // A copies a few things so its clock is ahead.
        for i in 0..3 {
            handle_a.send(EngineCommand::SendClipText(format!("mac clip {i}")));
        }
        let _ = wait_for(
            &mut ev_b,
            |e| matches!(e, EngineEvent::ClipTextReceived { text, .. } if text == "mac clip 2"),
        )
        .await;

        // B's process dies and restarts with the same identity + persisted peer table.
        let saved_peers = handle_b.paired_peers();
        handle_b.send(EngineCommand::Shutdown);
        task_b.await.unwrap().unwrap();
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerDisconnected(_))).await;

        // A real restart takes longer than the couple of milliseconds that A's burst of copies
        // put its clock ahead of wall time; an in-process one can be faster.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut cfg_b2 = cfg_b;
        cfg_b2.peers = saved_peers;
        let (eng_b2, handle_b2, mut ev_b2) = MeshEngine::new(cfg_b2);
        let task_b2 = tokio::spawn(async move { eng_b2.run().await });

        // Reconnect happens without any mDNS hint.
        let _ = wait_for(&mut ev_b2, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        handle_b2.send(EngineCommand::SendClipText(
            "copied on tablet after restart".into(),
        ));
        let got = wait_for(&mut ev_a, |e| {
            matches!(e, EngineEvent::ClipTextReceived { .. })
        })
        .await;
        let EngineEvent::ClipTextReceived { text, .. } = got else {
            unreachable!()
        };
        assert_eq!(text, "copied on tablet after restart");

        handle_a.send(EngineCommand::Shutdown);
        handle_b2.send(EngineCommand::Shutdown);
        task_a.await.unwrap().unwrap();
        task_b2.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn transitive_mesh_gossip_auto_connects_three_nodes() {
        let id_a = IdentityKeyPair::generate().unwrap();
        let id_b = IdentityKeyPair::generate().unwrap();
        let id_c = IdentityKeyPair::generate().unwrap();
        let dev_a = id_a.device_id();
        let dev_c = id_c.device_id();

        let mut cfg_a = EngineConfig::desktop(id_a, "Mac-A".into(), Platform::MacOs);
        let mut cfg_b = EngineConfig::desktop(id_b, "Phone-B".into(), Platform::AndroidPhone);
        let mut cfg_c = EngineConfig::desktop(id_c, "Win-C".into(), Platform::Windows);
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        cfg_c.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

        let (eng_a, handle_a, mut ev_a) = MeshEngine::new(cfg_a);
        let (eng_b, handle_b, mut ev_b) = MeshEngine::new(cfg_b);
        let (eng_c, handle_c, mut ev_c) = MeshEngine::new(cfg_c);
        let task_a = tokio::spawn(async move { eng_a.run().await });
        let task_b = tokio::spawn(async move { eng_b.run().await });
        let task_c = tokio::spawn(async move { eng_c.run().await });

        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::Listening(_))).await;
        let EngineEvent::Listening(addr_b) =
            wait_for(&mut ev_b, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        let _ = wait_for(&mut ev_c, |e| matches!(e, EngineEvent::Listening(_))).await;

        // 1. Pair A <-> B via QR.
        let uri_ab = handle_b.start_qr_pairing(vec![addr_b]).unwrap();
        handle_a.send(EngineCommand::PairWithUri(uri_ab));
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        // 2. Pair C <-> B via QR. A and C NEVER scan each other's QR!
        let uri_cb = handle_b.start_qr_pairing(vec![addr_b]).unwrap();
        handle_c.send(EngineCommand::PairWithUri(uri_cb));

        // 3. A and C must automatically learn of each other via PEER_ROSTER and connect directly!
        let _ = wait_for(
            &mut ev_a,
            |e| matches!(e, EngineEvent::PeerConnected(p) if p.device_id == dev_c),
        )
        .await;
        let _ = wait_for(
            &mut ev_c,
            |e| matches!(e, EngineEvent::PeerConnected(p) if p.device_id == dev_a),
        )
        .await;

        // Verify symmetric intro pair_keys match on A and C (so off-LAN BLE wake also works!).
        let key_on_a = handle_a.paired_peers().get(&dev_c).unwrap().pair_key;
        let key_on_c = handle_c.paired_peers().get(&dev_a).unwrap().pair_key;
        assert_eq!(key_on_a, key_on_c);

        // Shut down B, then verify A and C still talk directly without B!
        handle_b.send(EngineCommand::Shutdown);
        task_b.await.unwrap().unwrap();

        handle_a.send(EngineCommand::SendClipText("direct A to C".into()));
        let got = wait_for(&mut ev_c, |e| {
            matches!(e, EngineEvent::ClipTextReceived { from, text, .. } if *from == dev_a && text == "direct A to C")
        })
        .await;
        assert!(matches!(got, EngineEvent::ClipTextReceived { .. }));

        handle_a.send(EngineCommand::Shutdown);
        handle_c.send(EngineCommand::Shutdown);
        task_a.await.unwrap().unwrap();
        task_c.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn pause_disconnect_and_remove_peer_lifecycle() {
        let id_a = IdentityKeyPair::generate().unwrap();
        let id_b = IdentityKeyPair::generate().unwrap();
        let dev_b = id_b.device_id();

        let mut cfg_a = EngineConfig::desktop(id_a, "Mac-A".into(), Platform::MacOs);
        let mut cfg_b = EngineConfig::desktop(id_b, "Phone-B".into(), Platform::AndroidPhone);
        cfg_a.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        cfg_b.bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

        let (eng_a, handle_a, mut ev_a) = MeshEngine::new(cfg_a);
        let (eng_b, handle_b, mut ev_b) = MeshEngine::new(cfg_b);
        let task_a = tokio::spawn(async move { eng_a.run().await });
        let task_b = tokio::spawn(async move { eng_b.run().await });

        let EngineEvent::Listening(addr_a) =
            wait_for(&mut ev_a, |e| matches!(e, EngineEvent::Listening(_))).await
        else {
            unreachable!()
        };
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::Listening(_))).await;

        let uri = handle_a.start_qr_pairing(vec![addr_a]).unwrap();
        handle_b.send(EngineCommand::PairWithUri(uri));
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        // Pause A: disconnects active session and emits PausedChanged(true).
        handle_a.send(EngineCommand::SetPaused(true));
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PausedChanged(true))).await;
        assert!(handle_a.is_paused());
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerDisconnected(_))).await;

        // Resume A: reconnects automatically.
        handle_a.send(EngineCommand::SetPaused(false));
        let _ = wait_for(&mut ev_a, |e| {
            matches!(e, EngineEvent::PausedChanged(false))
        })
        .await;
        assert!(!handle_a.is_paused());
        let _ = wait_for(&mut ev_a, |e| matches!(e, EngineEvent::PeerConnected(_))).await;
        let _ = wait_for(&mut ev_b, |e| matches!(e, EngineEvent::PeerConnected(_))).await;

        // DisconnectPeer drops session but keeps peer paired so it can reconnect.
        handle_a.send(EngineCommand::DisconnectPeer(dev_b));
        let _ = wait_for(
            &mut ev_a,
            |e| matches!(e, EngineEvent::PeerDisconnected(id) if *id == dev_b),
        )
        .await;
        assert!(handle_a.paired_peers().get(&dev_b).is_some());

        // RemovePeer deletes peer from paired table and emits PeerRemoved.
        handle_a.send(EngineCommand::RemovePeer(dev_b));
        let _ = wait_for(
            &mut ev_a,
            |e| matches!(e, EngineEvent::PeerRemoved(id) if *id == dev_b),
        )
        .await;
        assert!(handle_a.paired_peers().get(&dev_b).is_none());

        handle_a.send(EngineCommand::Shutdown);
        handle_b.send(EngineCommand::Shutdown);
        task_a.await.unwrap().unwrap();
        task_b.await.unwrap().unwrap();
    }
}
