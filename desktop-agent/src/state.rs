//! Shared desktop agent state synchronized between the engine, tray/menu bar, and lazy `egui` UI.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use meshlink_engine::{ClipHistory, ConnectedPeerInfo, PairedPeer, PeerTable};
use meshlink_proto::msg::{
    CallLogEntry, ContactEntry, ImageFormat, NotifActionDesc, NotifPost, Platform, SmsEvent,
    SmsMessage, SmsThread,
};
use meshlink_proto::pairing::PairingUri;
use meshlink_proto::DeviceId;

use crate::settings::AppSettings;

/// Maximum mirrored notifications retained in memory (AGENTS.md §1 idle RAM budget).
pub const MAX_NOTIFICATIONS: usize = 40;
/// Maximum raw PNG app icon entries cached across `(device, package)` pairs (AGENTS.md §1).
pub const MAX_NOTIF_ICONS: usize = 64;
/// Maximum chronological activity feed items retained in memory.
pub const MAX_ACTIVITY_ITEMS: usize = 100;
/// Maximum SMS history rows retained in memory.
pub const MAX_SMS_HISTORY: usize = 50;
/// Hub sidebar width before the user drags its edge (points).
pub const DEFAULT_HUB_SIDEBAR_W: f32 = 232.0;

/// Hub window size and zoom state the user chose, in logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HubGeometry {
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

/// Current wall-clock time in Unix milliseconds.
pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Format a Unix-millisecond timestamp as a concise relative time string (`Just now`, `2m ago`, …).
pub fn relative_time(when_unix_ms: u64, now_ms: u64) -> String {
    if when_unix_ms == 0 || now_ms <= when_unix_ms {
        return "Just now".to_string();
    }
    let secs = (now_ms - when_unix_ms) / 1000;
    if secs < 10 {
        "Just now".to_string()
    } else if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

/// All sidebar destinations of the MeshLink Hub window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PopupTab {
    Overview,
    Widgets,
    Devices,
    Network,
    Notifications,
    Messages,
    CallsMessages,
    Contacts,
    ScreenSharing,
    FileTransfers,
    BrowseFiles,
    Clipboard,
    Hotspot,
    Activity,
    Settings,
}

impl PopupTab {
    pub const ALL: [PopupTab; 15] = [
        PopupTab::Overview,
        PopupTab::Widgets,
        PopupTab::Devices,
        PopupTab::Network,
        PopupTab::Notifications,
        PopupTab::Messages,
        PopupTab::CallsMessages,
        PopupTab::Contacts,
        PopupTab::ScreenSharing,
        PopupTab::FileTransfers,
        PopupTab::BrowseFiles,
        PopupTab::Clipboard,
        PopupTab::Hotspot,
        PopupTab::Activity,
        PopupTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PopupTab::Overview => "Home",
            PopupTab::Widgets => "Widgets",
            PopupTab::Devices => "Devices",
            PopupTab::Network => "Network",
            PopupTab::Notifications => "Notifications",
            PopupTab::Messages => "Messages",
            PopupTab::CallsMessages => "Calls",
            PopupTab::Contacts => "Contacts",
            PopupTab::ScreenSharing => "Screen Sharing",
            PopupTab::FileTransfers => "File Transfers",
            PopupTab::BrowseFiles => "Browse Files",
            PopupTab::Clipboard => "Clipboard",
            PopupTab::Hotspot => "Hotspot",
            PopupTab::Activity => "Activity",
            PopupTab::Settings => "Settings",
        }
    }
}

/// One paired device tracked dynamically (online or offline; no hardcoded device count cap).
#[derive(Debug, Clone)]
pub struct PairedDeviceUi {
    pub device_id: DeviceId,
    pub name: String,
    pub platform: Platform,
    pub online: bool,
    pub addr: Option<SocketAddr>,
    pub battery_percent: Option<u8>,
    pub last_seen_unix_ms: Option<u64>,
}

/// Non-PII activity log category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityCategory {
    Mesh,
    Device,
    Clipboard,
    Notification,
    Call,
    Sms,
    File,
    Screen,
    Hotspot,
    Settings,
}

impl ActivityCategory {
    pub fn label(self) -> &'static str {
        match self {
            ActivityCategory::Mesh => "Mesh",
            ActivityCategory::Device => "Device",
            ActivityCategory::Clipboard => "Clipboard",
            ActivityCategory::Notification => "Notification",
            ActivityCategory::Call => "Call",
            ActivityCategory::Sms => "SMS",
            ActivityCategory::File => "Files",
            ActivityCategory::Screen => "Screen",
            ActivityCategory::Hotspot => "Hotspot",
            ActivityCategory::Settings => "Settings",
        }
    }
}

/// One chronological non-PII event in the Activity feed (never stores phone numbers, OTPs, or body text).
#[derive(Debug, Clone)]
pub struct ActivityItem {
    pub timestamp_unix_ms: u64,
    pub category: ActivityCategory,
    pub summary: String,
}

/// State of one file transfer shown in the File Transfers view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStatus {
    Active,
    Done,
    Failed(String),
}

/// One file transfer (either direction) with live EWMA throughput for speed & ETA display.
#[derive(Debug, Clone)]
pub struct TransferUi {
    pub file_id: u64,
    pub peer: DeviceId,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub incoming: bool,
    pub status: TransferStatus,
    pub path: Option<PathBuf>,
    pub started_at: Instant,
    pub last_update: Instant,
    /// Estimated throughput in bytes per second.
    pub speed_bps: f64,
}

impl TransferUi {
    pub fn eta_secs(&self) -> Option<u64> {
        if self.status != TransferStatus::Active || self.total <= self.done || self.speed_bps < 1.0
        {
            return None;
        }
        let rem = (self.total - self.done) as f64;
        Some((rem / self.speed_bps).ceil() as u64)
    }
}

/// Active QR pairing state rendered both in terminal and in the Devices view.
#[derive(Debug, Clone)]
pub struct ActiveQr {
    pub uri: PairingUri,
    pub rgba_width: usize,
    pub rgba_height: usize,
    pub rgba: Vec<u8>,
}

/// Non-optimistic UI phase for cellular call control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallUiPhase {
    Ringing,
    Answering,
    Connected,
    Dialing,
    Ended,
    Failed(String),
}

/// Active call card synchronized with phone call state events.
#[derive(Debug, Clone)]
pub struct ActiveCall {
    pub from: DeviceId,
    pub from_name: String,
    pub call_id: u32,
    pub phase: CallUiPhase,
    pub number: Option<String>,
    pub contact_name: Option<String>,
    /// True when this computer initiated Answer or Dial.
    pub answered_here: bool,
    /// Phone speakerphone state when audio is on the phone (LAN hands-free control).
    pub phone_speaker: bool,
    /// Phone microphone mute state when audio is on the phone (LAN hands-free control).
    pub phone_muted: bool,
    pub started_at: Instant,
}

impl ActiveCall {
    pub fn display_caller(&self) -> &str {
        self.contact_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.number.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("Unknown Caller")
    }
}

/// Active incoming SMS alert with inline reply draft.
#[derive(Debug, Clone)]
pub struct ActiveSms {
    pub from: DeviceId,
    pub from_name: String,
    pub event: SmsEvent,
    pub reply_draft: String,
}

/// Recent SMS message (incoming or sent from this desktop).
#[derive(Debug, Clone)]
pub struct SmsHistoryEntry {
    pub device_name: String,
    pub address: String,
    pub contact_name: Option<String>,
    pub body: String,
    pub outgoing: bool,
    pub when_unix_ms: u64,
}

/// The phone's SMS inbox as browsed from the Hub (`SMS_THREADS_*` / `SMS_MSGS_*`).
///
/// Held only while the Hub window is open: it is cleared when the window closes so message
/// history never sits in the idle agent's memory (AGENTS.md §1).
#[derive(Debug, Default)]
pub struct SmsInbox {
    /// Phone the conversations came from.
    pub phone: Option<DeviceId>,
    /// Conversations, newest first.
    pub threads: Vec<SmsThread>,
    pub threads_more: bool,
    pub loading_threads: bool,
    /// Whether the conversation list has been requested since the window opened.
    pub requested: bool,
    /// Open conversation.
    pub selected: Option<u64>,
    /// Messages of the open conversation, oldest first.
    pub messages: Vec<SmsMessage>,
    pub messages_more: bool,
    pub loading_messages: bool,
    /// True while an "older messages" page is in flight (prepend instead of replace).
    pub loading_older: bool,
    /// Composer for the open conversation.
    pub draft: String,
    /// New-conversation composer (`Some(recipient)` while open).
    pub compose_to: Option<String>,
    pub search: String,
}

/// Another device's shared files, as browsed from the Hub. Cleared when the window closes.
#[derive(Debug, Default)]
pub struct FileBrowser {
    pub device: Option<DeviceId>,
    /// Open folders below the top level: `(wire path, name)`.
    pub stack: Vec<(String, String)>,
    pub entries: Vec<meshlink_proto::msg::FsEntry>,
    pub more: bool,
    pub loading_since: Option<std::time::Instant>,
    /// Latest listing request; older answers are ignored.
    pub request_id: u32,
    /// Latest download request, so a refusal can be told apart from a listing.
    pub get_id: u32,
    pub error: Option<String>,
    pub status: String,
    pub thumbs_asked: std::collections::HashSet<String>,
    /// PNG previews waiting to become textures.
    pub thumbs: Vec<(String, Vec<u8>)>,
}

impl FileBrowser {
    /// Wire path of the open folder (empty = top level).
    pub fn path(&self) -> &str {
        self.stack.last().map_or("", |(p, _)| p.as_str())
    }

    /// Start (or continue) listing the open folder; returns the request to send.
    pub fn begin_list(&mut self, append: bool) -> Option<meshlink_proto::msg::FsListReq> {
        if !append {
            self.entries.clear();
            self.thumbs_asked.clear();
            self.thumbs.clear();
        }
        self.more = false;
        self.error = None;
        self.request_id = self.request_id.wrapping_add(1);
        self.loading_since = Some(std::time::Instant::now());
        Some(meshlink_proto::msg::FsListReq {
            request_id: self.request_id,
            path: meshlink_proto::BStr::new(self.path()).ok()?,
            offset: u32::try_from(self.entries.len()).ok()?,
            limit: 100,
        })
    }
}

impl SmsInbox {
    /// Total unread messages across loaded conversations.
    pub fn unread(&self) -> u32 {
        self.threads.iter().map(|t| t.unread).sum()
    }

    /// Find a conversation whose participants include `number` (digits compared).
    pub fn thread_for_number(&self, number: &str) -> Option<u64> {
        let want: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
        if want.len() < 4 {
            return None;
        }
        let tail = |s: &str| -> String {
            let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            d.chars().rev().take(10).collect()
        };
        let want_tail = tail(&want);
        self.threads
            .iter()
            .find(|t| t.addresses.iter().any(|a| tail(a.as_str()) == want_tail))
            .map(|t| t.thread_id)
    }

    /// Fold a live incoming/outgoing message into the loaded conversations.
    pub fn apply_live_message(&mut self, msg: &SmsMessage, contact_name: Option<String>) {
        if self.selected == Some(msg.thread_id)
            && !self.messages.iter().any(|m| m.id == msg.id && m.id != 0)
        {
            self.messages.push(msg.clone());
        }
        if let Some(pos) = self
            .threads
            .iter()
            .position(|t| t.thread_id == msg.thread_id)
        {
            let mut t = self.threads.remove(pos);
            t.snippet = msg.body.clone();
            t.last_unix_ms = msg.when_unix_ms;
            if !msg.outgoing && self.selected != Some(msg.thread_id) {
                t.unread = t.unread.saturating_add(1);
            }
            self.threads.insert(0, t);
        } else if self.requested && msg.thread_id != 0 {
            if let Ok(addresses) = meshlink_proto::BVec::new(vec![msg.address.clone()]) {
                self.threads.insert(
                    0,
                    SmsThread {
                        thread_id: msg.thread_id,
                        addresses,
                        contact_name: contact_name.map(|n| meshlink_proto::BStr::truncated(&n)),
                        snippet: msg.body.clone(),
                        last_unix_ms: msg.when_unix_ms,
                        unread: u32::from(!msg.outgoing),
                    },
                );
            }
        }
    }
}

/// Mirrored notification enriched with source device metadata, smart OTP extraction, and reply drafts.
#[derive(Debug, Clone)]
pub struct MirroredNotif {
    pub from_id: DeviceId,
    pub from_name: String,
    pub from_platform: Platform,
    pub key: String,
    pub app_package: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub when_unix_ms: u64,
    pub _received_unix_ms: u64,
    pub actions: Vec<NotifActionDesc>,
    /// Inline reply drafts keyed by Android `action_index`.
    pub reply_drafts: HashMap<u8, String>,
    /// Context-aware extracted OTP code (if any).
    pub otp: Option<String>,
}

/// Latest encoded frame received from a peer currently sharing its screen.
#[derive(Debug, Clone)]
pub struct RemoteScreenFrame {
    pub from: DeviceId,
    pub from_name: String,
    pub seq: u32,
    pub width: u16,
    pub height: u16,
    pub format: ImageFormat,
    pub bytes: Vec<u8>,
    pub received_at: Instant,
    pub fps_est: f32,
}

/// Active phone hotspot credentials received over LAN or BLE wake.
#[derive(Debug, Clone)]
pub struct HotspotCreds {
    pub phone_id: DeviceId,
    pub ssid: String,
    pub passphrase: String,
    pub go_ip: std::net::Ipv4Addr,
    pub port: u16,
}

/// Central desktop state.
pub struct AppState {
    pub local_device_id: DeviceId,
    pub local_name: String,
    pub listen_port: u16,
    pub settings: AppSettings,
    /// Dynamic map of ALL paired devices (online and offline).
    pub paired_devices: BTreeMap<DeviceId, PairedDeviceUi>,
    /// Online peer table (mirrors online entries in `paired_devices`).
    pub connected_peers: BTreeMap<DeviceId, ConnectedPeerInfo>,
    pub clip_history: ClipHistory,
    pub clipboard_status: String,
    pub active_qr: Option<ActiveQr>,
    /// Manual pairing URI input (camera-less / desktop-to-desktop pairing).
    pub pair_uri_input: String,
    pub pair_status: String,
    /// Two-step confirmation for removing a paired device.
    pub confirm_remove_peer: Option<DeviceId>,
    pub active_call: Option<ActiveCall>,
    /// Bluetooth hands-free (call audio on this computer) link status.
    pub handsfree: crate::handsfree::HandsFreeStatus,
    pub active_sms: Option<ActiveSms>,
    pub sms_history: Vec<SmsHistoryEntry>,
    /// Phone SMS conversations browsed from the Messages page.
    pub sms_inbox: SmsInbox,
    /// Files of another device browsed from the Browse Files page.
    pub file_browser: FileBrowser,
    /// Selected target Android phone when multiple phones are paired/connected.
    pub selected_phone_id: Option<DeviceId>,
    /// Mirrored phone/tablet notifications, newest first (capped at [`MAX_NOTIFICATIONS`]).
    pub notifications: Vec<MirroredNotif>,
    /// Optional filter in the Notification Center by source device.
    pub notif_device_filter: Option<DeviceId>,
    /// Cached raw PNG app icons keyed by `(from_id, app_package)` (capped at [`MAX_NOTIF_ICONS`]).
    pub notif_icons_scoped: HashMap<(DeviceId, String), Vec<u8>>,
    /// Fallback raw PNG app icon cache keyed by `app_package` (capped at [`MAX_NOTIF_ICONS`]).
    pub notif_icons_by_pkg: HashMap<String, Vec<u8>>,
    /// Brief feedback under the Notifications view.
    pub notif_status: String,
    /// Recent file transfers, newest first (max 30).
    pub transfers: Vec<TransferUi>,
    /// Target for files sent from File Transfers (`None` = every connected device).
    pub file_target: Option<DeviceId>,
    /// Where received files are saved.
    pub download_dir: PathBuf,
    pub hotspot_status: String,
    pub hotspot_creds: Option<HotspotCreds>,
    /// Set while another device is ringing this computer via Find My Device.
    pub ringing_from: Option<(DeviceId, String)>,
    /// Phone dialer number input.
    pub dial_input: String,
    /// Feedback shown under the dialer.
    pub dial_status: String,
    /// Search filter for the Contacts view.
    pub contact_search: String,
    /// Contacts synced from the connected Android Phone.
    pub contacts: Vec<ContactEntry>,
    /// Recent call log entries synced from the connected Android Phone.
    pub call_log: Vec<CallLogEntry>,
    /// Whether this computer is currently sharing its screen.
    pub sharing_screen: bool,
    /// Status text shown on the Screen Sharing view.
    pub screen_status: String,
    /// Pending consent prompt when a peer asks to view our screen (`(device_id, peer_name)`).
    pub pending_screen_request: Option<(DeviceId, String)>,
    /// Single latest remote screen frame when viewing another peer's screen.
    pub remote_screen: Option<RemoteScreenFrame>,
    /// Chronological non-PII activity feed (newest first, capped at [`MAX_ACTIVITY_ITEMS`]).
    pub activity: VecDeque<ActivityItem>,
    /// Brief feedback shown on Settings actions.
    pub settings_status: String,
    pub active_tab: PopupTab,
    /// Hub window geometry, remembered while the agent runs so reopening the Hub restores the
    /// size the user picked (memory only: the window itself is destroyed on close).
    pub hub_geometry: Option<HubGeometry>,
    /// Hub sidebar width chosen by dragging its edge (points).
    pub hub_sidebar_w: f32,
    /// User-arranged widget board (Hub → Widgets), persisted to `widgets.bin`.
    pub board: crate::board::WidgetBoard,
}

impl AppState {
    pub fn new(
        local_device_id: DeviceId,
        local_name: String,
        listen_port: u16,
        settings: AppSettings,
        initial_peers: &PeerTable,
    ) -> Self {
        let mut st = Self {
            local_device_id,
            local_name,
            listen_port,
            settings,
            paired_devices: BTreeMap::new(),
            connected_peers: BTreeMap::new(),
            clip_history: ClipHistory::new(),
            clipboard_status: String::new(),
            active_qr: None,
            pair_uri_input: String::new(),
            pair_status: String::new(),
            confirm_remove_peer: None,
            active_call: None,
            handsfree: Default::default(),
            active_sms: None,
            sms_history: Vec::new(),
            sms_inbox: SmsInbox::default(),
            file_browser: FileBrowser::default(),
            selected_phone_id: None,
            notifications: Vec::new(),
            notif_device_filter: None,
            notif_icons_scoped: HashMap::new(),
            notif_icons_by_pkg: HashMap::new(),
            notif_status: String::new(),
            transfers: Vec::new(),
            file_target: None,
            download_dir: default_download_dir(),
            hotspot_status: "Idle".into(),
            hotspot_creds: None,
            ringing_from: None,
            dial_input: String::new(),
            dial_status: String::new(),
            contact_search: String::new(),
            contacts: Vec::new(),
            call_log: Vec::new(),
            sharing_screen: false,
            screen_status: "Idle".into(),
            pending_screen_request: None,
            remote_screen: None,
            activity: VecDeque::new(),
            settings_status: String::new(),
            active_tab: PopupTab::Overview,
            hub_geometry: None,
            hub_sidebar_w: DEFAULT_HUB_SIDEBAR_W,
            board: crate::board::WidgetBoard::default(),
        };
        st.sync_peer_table(initial_peers);
        st
    }

    /// Synchronize the dynamic `paired_devices` table from the engine's authoritative `PeerTable`.
    pub fn sync_peer_table(&mut self, table: &PeerTable) {
        let mut present = std::collections::HashSet::new();
        for peer in table.iter() {
            present.insert(peer.device_id);
            let online_info = self.connected_peers.get(&peer.device_id);
            let entry = self
                .paired_devices
                .entry(peer.device_id)
                .or_insert_with(|| PairedDeviceUi {
                    device_id: peer.device_id,
                    name: peer.name.clone(),
                    platform: peer.platform,
                    online: false,
                    addr: peer.last_addr,
                    battery_percent: None,
                    last_seen_unix_ms: None,
                });
            entry.name = peer.name.clone();
            entry.platform = peer.platform;
            if let Some(live) = online_info {
                entry.online = true;
                entry.addr = Some(live.addr);
                entry.battery_percent = live.battery_percent;
            } else {
                entry.online = false;
                if peer.last_addr.is_some() {
                    entry.addr = peer.last_addr;
                }
            }
        }
        self.paired_devices.retain(|id, _| present.contains(id));
    }

    pub fn record_paired(&mut self, peer: &PairedPeer) {
        let now = now_unix_ms();
        let online = self.connected_peers.contains_key(&peer.device_id);
        let entry = self
            .paired_devices
            .entry(peer.device_id)
            .or_insert_with(|| PairedDeviceUi {
                device_id: peer.device_id,
                name: peer.name.clone(),
                platform: peer.platform,
                online,
                addr: peer.last_addr,
                battery_percent: None,
                last_seen_unix_ms: Some(now),
            });
        entry.name = peer.name.clone();
        entry.platform = peer.platform;
        if peer.last_addr.is_some() {
            entry.addr = peer.last_addr;
        }
        entry.last_seen_unix_ms = Some(now);
    }

    pub fn record_peer_connected(&mut self, info: ConnectedPeerInfo) {
        let now = now_unix_ms();
        let id = info.device_id;
        let entry = self
            .paired_devices
            .entry(id)
            .or_insert_with(|| PairedDeviceUi {
                device_id: id,
                name: info.name.clone(),
                platform: info.platform,
                online: true,
                addr: Some(info.addr),
                battery_percent: info.battery_percent,
                last_seen_unix_ms: Some(now),
            });
        entry.name = info.name.clone();
        entry.platform = info.platform;
        entry.online = true;
        entry.addr = Some(info.addr);
        entry.battery_percent = info.battery_percent;
        entry.last_seen_unix_ms = Some(now);
        self.connected_peers.insert(id, info);
        if self.selected_phone_id.is_none() {
            if let Some(p) = self.preferred_phone() {
                self.selected_phone_id = Some(p.device_id);
            }
        }
    }

    pub fn record_peer_disconnected(&mut self, id: DeviceId) {
        self.connected_peers.remove(&id);
        if let Some(dev) = self.paired_devices.get_mut(&id) {
            dev.online = false;
            dev.last_seen_unix_ms = Some(now_unix_ms());
        }
        if self.selected_phone_id == Some(id) {
            self.selected_phone_id = self.preferred_phone().map(|p| p.device_id);
        }
    }

    pub fn record_peer_removed(&mut self, id: DeviceId) {
        self.connected_peers.remove(&id);
        self.paired_devices.remove(&id);
        if self.confirm_remove_peer == Some(id) {
            self.confirm_remove_peer = None;
        }
        if self.file_target == Some(id) {
            self.file_target = None;
        }
        if self.notif_device_filter == Some(id) {
            self.notif_device_filter = None;
        }
        if self.selected_phone_id == Some(id) {
            self.selected_phone_id = self.preferred_phone().map(|p| p.device_id);
        }
        self.notifications.retain(|n| n.from_id != id);
        self.notif_icons_scoped.retain(|(dev, _), _| *dev != id);
    }

    /// Resolve display name & platform for a peer (works for both online and offline paired devices).
    pub fn peer_identity(&self, id: DeviceId) -> (String, Platform) {
        if let Some(p) = self.connected_peers.get(&id) {
            return (p.name.clone(), p.platform);
        }
        if let Some(p) = self.paired_devices.get(&id) {
            return (p.name.clone(), p.platform);
        }
        ("Paired Device".to_string(), Platform::Unknown(0))
    }

    /// Return the currently selected online Android Phone, falling back to the first online Android Phone.
    pub fn preferred_phone(&self) -> Option<&ConnectedPeerInfo> {
        if let Some(sel) = self.selected_phone_id {
            if let Some(p) = self.connected_peers.get(&sel) {
                if p.platform == Platform::AndroidPhone {
                    return Some(p);
                }
            }
        }
        self.connected_peers
            .values()
            .find(|p| p.platform == Platform::AndroidPhone)
    }

    /// Push a non-PII event into the chronological Activity ring buffer (newest first, max 100).
    pub fn push_activity(&mut self, category: ActivityCategory, summary: impl Into<String>) {
        self.activity.push_front(ActivityItem {
            timestamp_unix_ms: now_unix_ms(),
            category,
            summary: summary.into(),
        });
        while self.activity.len() > MAX_ACTIVITY_ITEMS {
            self.activity.pop_back();
        }
    }

    /// Insert or replace an enriched mirrored notification (newest first, capped at [`MAX_NOTIFICATIONS`]).
    /// Preserves any in-progress reply drafts if the same notification key is updated.
    pub fn upsert_notif(&mut self, from_id: DeviceId, notif: NotifPost) {
        let (from_name, from_platform) = self.peer_identity(from_id);
        let key_str = notif.key.as_str().to_owned();
        let existing_drafts = self
            .notifications
            .iter()
            .position(|n| n.from_id == from_id && n.key == key_str)
            .map(|idx| self.notifications.remove(idx).reply_drafts)
            .unwrap_or_default();
        let title = notif.title.into_string();
        let body = notif.text.into_string();
        let otp = crate::otp::extract_otp(&title, &body);
        let now = now_unix_ms();
        let when_unix_ms = if notif.when_unix_ms > 0 {
            notif.when_unix_ms
        } else {
            now
        };
        let app_package = notif.app_package.into_string();
        let app_name_raw = notif.app_name.into_string();
        let app_name = if app_name_raw.is_empty() {
            app_package.clone()
        } else {
            app_name_raw
        };
        self.notifications.insert(
            0,
            MirroredNotif {
                from_id,
                from_name,
                from_platform,
                key: key_str,
                app_package,
                app_name,
                title,
                body,
                when_unix_ms,
                _received_unix_ms: now,
                actions: notif.actions.into_vec(),
                reply_drafts: existing_drafts,
                otp,
            },
        );
        self.notifications.truncate(MAX_NOTIFICATIONS);
    }

    /// Remove any mirrored notification matching `key` (optionally scoped to `from`).
    pub fn remove_notif(&mut self, from: Option<DeviceId>, key: &str) -> bool {
        let before = self.notifications.len();
        self.notifications
            .retain(|n| !(n.key == key && from.is_none_or(|f| n.from_id == f)));
        self.notifications.len() != before
    }

    /// Cache raw PNG icon bytes keyed by `(from_id, app_package)` plus fallback by `app_package`.
    pub fn cache_notif_icon(&mut self, from_id: DeviceId, app_package: String, png_bytes: Vec<u8>) {
        let scoped_key = (from_id, app_package.clone());
        if !self.notif_icons_scoped.contains_key(&scoped_key)
            && self.notif_icons_scoped.len() >= MAX_NOTIF_ICONS
        {
            let evict = self
                .notif_icons_scoped
                .keys()
                .find(|(dev, pkg)| {
                    !self
                        .notifications
                        .iter()
                        .any(|n| n.from_id == *dev && n.app_package == *pkg)
                })
                .or_else(|| self.notif_icons_scoped.keys().next())
                .cloned();
            if let Some(k) = evict {
                self.notif_icons_scoped.remove(&k);
            }
        }
        self.notif_icons_scoped
            .insert(scoped_key, png_bytes.clone());

        if !self.notif_icons_by_pkg.contains_key(&app_package)
            && self.notif_icons_by_pkg.len() >= MAX_NOTIF_ICONS
        {
            let evict = self
                .notif_icons_by_pkg
                .keys()
                .find(|pkg| !self.notifications.iter().any(|n| n.app_package == **pkg))
                .or_else(|| self.notif_icons_by_pkg.keys().next())
                .cloned();
            if let Some(k) = evict {
                self.notif_icons_by_pkg.remove(&k);
            }
        }
        self.notif_icons_by_pkg.insert(app_package, png_bytes);
    }

    /// Resolve cached app icon PNG bytes for `(from_id, app_package)`, falling back to `app_package`.
    pub fn resolve_notif_icon(&self, from_id: DeviceId, app_package: &str) -> Option<&[u8]> {
        self.notif_icons_scoped
            .get(&(from_id, app_package.to_owned()))
            .or_else(|| self.notif_icons_by_pkg.get(app_package))
            .map(Vec::as_slice)
    }

    /// Push one SMS entry into local session history (newest first, capped at [`MAX_SMS_HISTORY`]).
    pub fn push_sms_history(&mut self, entry: SmsHistoryEntry) {
        self.sms_history.insert(0, entry);
        self.sms_history.truncate(MAX_SMS_HISTORY);
    }

    /// Insert or update a transfer row (newest first, capped at 30), computing EWMA throughput.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_transfer(
        &mut self,
        file_id: u64,
        peer: DeviceId,
        name: String,
        done: u64,
        total: u64,
        incoming: bool,
        status: TransferStatus,
        path: Option<PathBuf>,
    ) {
        let now = Instant::now();
        if let Some(existing) = self
            .transfers
            .iter_mut()
            .find(|x| x.file_id == file_id && x.peer == peer && x.incoming == incoming)
        {
            let dt = now.duration_since(existing.last_update).as_secs_f64();
            if done > existing.done && dt > 0.01 {
                let inst_bps = (done - existing.done) as f64 / dt;
                existing.speed_bps = if existing.speed_bps > 0.0 {
                    existing.speed_bps * 0.65 + inst_bps * 0.35
                } else {
                    inst_bps
                };
            } else if status != TransferStatus::Active {
                let total_dt = now.duration_since(existing.started_at).as_secs_f64();
                if total_dt > 0.01 && done > 0 {
                    existing.speed_bps = done as f64 / total_dt;
                }
            }
            existing.name = name;
            existing.done = done;
            if total > 0 {
                existing.total = total;
            }
            existing.status = status;
            existing.last_update = now;
            if path.is_some() {
                existing.path = path;
            }
            return;
        }
        self.transfers.insert(
            0,
            TransferUi {
                file_id,
                peer,
                name,
                done,
                total,
                incoming,
                status,
                path,
                started_at: now,
                last_update: now,
                speed_bps: 0.0,
            },
        );
        self.transfers.truncate(30);
    }

    /// Live one-line Mesh status summary shown in the native menu bar and Overview header.
    pub fn mesh_status_line(&self) -> String {
        if self.settings.connections_paused {
            return "Mesh: Paused".to_string();
        }
        let online = self.connected_peers.len();
        let paired = self.paired_devices.len();
        if online > 0 {
            format!("Mesh: Connected ({online} online / {paired} paired)")
        } else if paired > 0 {
            format!("Mesh: Listening (0 online / {paired} paired)")
        } else {
            "Mesh: Listening (0 connected)".to_string()
        }
    }

    pub fn platform_label(p: Platform) -> &'static str {
        match p {
            Platform::MacOs => "Mac",
            Platform::Windows => "Windows",
            Platform::AndroidPhone => "Phone",
            Platform::AndroidTablet => "Tablet",
            Platform::Unknown(_) => "Device",
        }
    }

    pub fn platform_full_label(p: Platform) -> &'static str {
        match p {
            Platform::MacOs => "macOS",
            Platform::Windows => "Windows 11",
            Platform::AndroidPhone => "Android Phone",
            Platform::AndroidTablet => "Android Tablet",
            Platform::Unknown(_) => "Device",
        }
    }
}

/// `~/Downloads/MeshLink` (macOS) or `%USERPROFILE%\Downloads\MeshLink` (Windows).
pub fn default_download_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Downloads").join("MeshLink")
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshlink_proto::{BStr, BVec};

    fn dummy_notif(key: &str, pkg: &str, title: &str, text: &str) -> NotifPost {
        NotifPost {
            key: BStr::truncated(key),
            app_package: BStr::truncated(pkg),
            app_name: BStr::truncated("App"),
            title: BStr::truncated(title),
            text: BStr::truncated(text),
            when_unix_ms: 0,
            actions: BVec::default(),
            icon_sha256: None,
        }
    }

    fn make_state() -> AppState {
        AppState::new(
            DeviceId([1u8; 16]),
            "Mac".into(),
            47820,
            AppSettings::default(),
            &PeerTable::new(),
        )
    }

    #[test]
    fn notifications_replace_same_key_and_cap_and_track_source_device() {
        let dev = DeviceId([9u8; 16]);
        let mut st = make_state();
        st.record_peer_connected(ConnectedPeerInfo {
            device_id: dev,
            name: "Galaxy S23 Ultra".into(),
            platform: Platform::AndroidPhone,
            addr: "192.168.1.50:47820".parse().unwrap(),
            battery_percent: Some(85),
        });
        for i in 0..50 {
            st.upsert_notif(
                dev,
                dummy_notif(&format!("k{i}"), "com.app", "Title", "Body"),
            );
        }
        assert_eq!(st.notifications.len(), MAX_NOTIFICATIONS);
        assert_eq!(st.notifications[0].key, "k49");
        assert_eq!(st.notifications[0].from_name, "Galaxy S23 Ultra");
        assert_eq!(st.notifications[0].from_platform, Platform::AndroidPhone);

        st.upsert_notif(
            dev,
            dummy_notif("k15", "com.app", "Login", "Your OTP is 482910"),
        );
        assert_eq!(st.notifications.len(), MAX_NOTIFICATIONS);
        assert_eq!(st.notifications[0].key, "k15");
        assert_eq!(st.notifications[0].otp.as_deref(), Some("482910"));

        assert!(st.remove_notif(Some(dev), "k15"));
        assert!(!st.remove_notif(Some(dev), "k15"));
        assert_eq!(st.notifications.len(), MAX_NOTIFICATIONS - 1);
    }

    #[test]
    fn notif_icons_resolve_scoped_and_fallback_and_cap_at_64() {
        let dev_a = DeviceId([2u8; 16]);
        let dev_b = DeviceId([3u8; 16]);
        let mut st = make_state();
        st.cache_notif_icon(dev_a, "com.whatsapp".into(), vec![10, 20]);
        assert_eq!(
            st.resolve_notif_icon(dev_a, "com.whatsapp"),
            Some([10u8, 20].as_slice())
        );
        // Fallback by package name for another device that hasn't sent its own icon yet.
        assert_eq!(
            st.resolve_notif_icon(dev_b, "com.whatsapp"),
            Some([10u8, 20].as_slice())
        );
        // Device-specific icon overrides fallback.
        st.cache_notif_icon(dev_b, "com.whatsapp".into(), vec![99]);
        assert_eq!(
            st.resolve_notif_icon(dev_b, "com.whatsapp"),
            Some([99u8].as_slice())
        );
        assert_eq!(
            st.resolve_notif_icon(dev_a, "com.whatsapp"),
            Some([10u8, 20].as_slice())
        );

        for i in 0..80 {
            st.cache_notif_icon(dev_a, format!("com.pkg.{i}"), vec![1, 2, 3]);
        }
        assert_eq!(st.notif_icons_scoped.len(), MAX_NOTIF_ICONS);
        assert_eq!(st.notif_icons_by_pkg.len(), MAX_NOTIF_ICONS);
    }

    #[test]
    fn activity_ring_buffer_caps_at_100() {
        let mut st = make_state();
        for i in 0..130 {
            st.push_activity(ActivityCategory::Mesh, format!("event {i}"));
        }
        assert_eq!(st.activity.len(), MAX_ACTIVITY_ITEMS);
        assert_eq!(st.activity.front().unwrap().summary, "event 129");
    }

    #[test]
    fn dynamic_paired_devices_supports_many_and_removal() {
        let mut st = make_state();
        for i in 0..10u8 {
            let id = DeviceId([i + 10; 16]);
            st.record_paired(&PairedPeer {
                device_id: id,
                public_key: [i; 32],
                name: format!("Device {i}"),
                platform: Platform::AndroidTablet,
                pair_key: [0; 32],
                last_addr: None,
            });
        }
        assert_eq!(st.paired_devices.len(), 10);
        let remove_id = DeviceId([12; 16]);
        st.record_peer_removed(remove_id);
        assert_eq!(st.paired_devices.len(), 9);
        assert!(!st.paired_devices.contains_key(&remove_id));
    }

    fn sms(id: u64, thread_id: u64, addr: &str, body: &str, outgoing: bool) -> SmsMessage {
        SmsMessage {
            id,
            thread_id,
            address: meshlink_proto::BStr::truncated(addr),
            body: meshlink_proto::BStr::truncated(body),
            when_unix_ms: id * 1000,
            outgoing,
            read: outgoing,
        }
    }

    #[test]
    fn sms_inbox_matches_numbers_and_folds_live_messages() {
        let mut inbox = SmsInbox {
            requested: true,
            ..Default::default()
        };
        inbox.apply_live_message(
            &sms(1, 7, "+91 98765 43210", "hi", false),
            Some("Asha".into()),
        );
        assert_eq!(inbox.threads.len(), 1);
        assert_eq!(inbox.unread(), 1);
        // Same number written differently resolves to the same conversation.
        assert_eq!(inbox.thread_for_number("9876543210"), Some(7));
        assert_eq!(inbox.thread_for_number("12"), None);

        // A second conversation moves to the top; reading the open one does not add unread.
        inbox.apply_live_message(&sms(2, 9, "+15550100", "yo", false), None);
        assert_eq!(inbox.threads[0].thread_id, 9);
        inbox.selected = Some(7);
        inbox.apply_live_message(&sms(3, 7, "+91 98765 43210", "again", false), None);
        assert_eq!(inbox.threads[0].thread_id, 7);
        assert_eq!(inbox.threads[0].unread, 1);
        assert_eq!(inbox.messages.len(), 1);
        assert_eq!(inbox.threads[0].snippet.as_str(), "again");
    }
}
