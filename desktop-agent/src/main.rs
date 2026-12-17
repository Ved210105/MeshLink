//! MeshLink desktop agent (macOS Apple Silicon + Windows 11 x86_64).
//!
//! Architecture (AGENTS.md §1–§2):
//! - Main thread runs the `winit` event loop + native menu bar (pure AppKit on macOS,
//!   `tray-icon` + `muda` on Windows).
//! - One worker thread runs a `tokio` **`current_thread`** runtime hosting `MeshEngine` and BLE wake.
//! - The `egui` Hub window is created lazily and completely destroyed on close (idle RAM ≤ 15 MB).
//! - Local clipboard changes are captured via `NSPasteboard` (macOS) / `AddClipboardFormatListener`
//!   (Windows) with SHA-256 echo suppression and privacy-marker filtering.

// Release builds on Windows run as a GUI-subsystem app: no console window in the background.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod autostart;
mod ble;
mod board;
mod diag;
mod dib;
mod discovery;
mod handsfree;
mod otp;
mod platform;
mod qr;
mod ringer;
mod screen;
mod settings;
mod share;
mod state;
mod tray;
mod ui;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use meshlink_crypto::store::load_or_create_identity;
use meshlink_crypto::{IdentityKeyPair, SecretStore};
use meshlink_engine::{
    image_to_png, ClipHistoryItem, ClipPayload, EngineCommand, EngineConfig, EngineEvent,
    EngineHandle, MeshEngine, PeerTable,
};
use meshlink_proto::ble::WakeOp;
use meshlink_proto::chunk::sha256;
use meshlink_proto::msg::{
    CallLogReq, CallState, ContactsReq, DialCommand, FsGet, FsThumbReq, FsThumbResp, HotspotAction,
    HotspotMode, HotspotWakeCommand, ImageFormat, NotifRemoved, Platform, ScreenAction,
    ScreenControl, SmsMessage, SmsMsgsReq, SmsThreadsReq,
};
use meshlink_proto::pairing::PairingUri;
use meshlink_proto::{BStr, ClipId};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::discovery::{local_lan_addrs, Discovery};
use crate::platform::{
    clipboard_backend, device_hostname, local_platform, secret_store, ClipboardBackend,
    ClipboardContent,
};
use crate::qr::{render_qr_rgba, render_terminal_qr};
use crate::ringer::DesktopRinger;
use crate::screen::ScreenSharer;
use crate::settings::AppSettings;
use crate::state::{
    now_unix_ms, ActiveCall, ActiveQr, ActiveSms, ActivityCategory, AppState, CallUiPhase,
    HotspotCreds, PopupTab, RemoteScreenFrame, SmsHistoryEntry, TransferStatus,
};
use crate::tray::{MenuSnapshot, TrayAction, TrayController};
use crate::ui::{PopupWindow, UiAction};

const PEERS_SECRET_NAME: &str = "meshlink.peers.v1";

#[derive(Debug)]
enum UserEvent {
    Engine(EngineEvent),
    Tray(TrayAction),
    HotspotResult(Result<String, String>),
    HotspotCreds(HotspotCreds),
    /// A local OS clipboard change (already filtered for privacy markers and own writes).
    LocalClip(ClipboardContent),
    /// Screen capture thread reported a fatal startup/permission error.
    ScreenError(String),
    /// One-shot ~1s post-startup diagnostic check for the macOS menu-bar status item.
    DiagnoseMenuBar,
    /// Host computer woke from sleep — trigger immediate LAN peer reconnect probe.
    SystemWoke,
    /// Identity + peer table read from secure storage on the `meshlink-keychain` thread.
    SecretsLoaded(Result<LoadedSecrets, String>),
    /// Bluetooth hands-free (call audio) event from the platform HFP stack.
    HandsFree(crate::handsfree::HfpEvent),
}

/// Secrets read off the main thread at startup (a macOS Keychain prompt can block this read for
/// as long as the user leaves it unanswered, so it must never run before the menu-bar icon exists).
struct LoadedSecrets {
    identity: IdentityKeyPair,
    peers: PeerTable,
}

impl std::fmt::Debug for LoadedSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print key material.
        f.debug_struct("LoadedSecrets")
            .field("device_id", &self.identity.device_id())
            .field("peers", &"<redacted>")
            .finish()
    }
}

struct DesktopApp {
    state: AppState,
    engine: EngineHandle,
    clipboard: Arc<dyn ClipboardBackend>,
    store: Arc<dyn SecretStore>,
    tray: Option<TrayController>,
    popup: Option<PopupWindow>,
    ringer: DesktopRinger,
    /// Bluetooth hands-free link carrying cellular call audio to this computer.
    handsfree: crate::handsfree::HandsFreeBridge,
    screen_sharer: ScreenSharer,
    proxy: EventLoopProxy<UserEvent>,
    tokio_tx: tokio::sync::mpsc::UnboundedSender<BgTask>,
    _discovery: Option<Discovery>,
    _reopen_guard: Option<crate::platform::ReopenGuard>,
    _wake_guard: Option<crate::platform::WakeGuard>,
    _notify_guard: Option<crate::platform::NotifyGuard>,
    open_qr_on_start: bool,
    open_hub_on_start: bool,
    restart_requested: bool,
    /// Counter for history ids of local copies (remote clips carry random u128 ids).
    local_clip_seq: u128,
}

enum BgTask {
    BleHotspotWake {
        local_id: meshlink_proto::DeviceId,
        phone_id: meshlink_proto::DeviceId,
        pair_key: [u8; 32],
        engine: EngineHandle,
    },
    JoinHotspot {
        creds: HotspotCreds,
        engine: EngineHandle,
    },
}

impl DesktopApp {
    fn open_popup(&mut self, event_loop: &ActiveEventLoop, tab: PopupTab) {
        self.state.active_tab = tab;
        if let Some(p) = &self.popup {
            platform::activate_app();
            p.focus();
            return;
        }
        match PopupWindow::create(
            event_loop,
            self.state.settings.theme,
            self.state.hub_geometry,
        ) {
            Ok(p) => {
                platform::activate_app();
                p.focus();
                self.popup = Some(p);
            }
            Err(e) => eprintln!("[meshlink] popup create failed: {e}"),
        }
    }

    fn save_settings(&mut self, status_ok: &str) {
        match self.state.settings.save() {
            Ok(()) => {
                self.state.settings_status = status_ok.to_string();
                self.state
                    .push_activity(ActivityCategory::Settings, status_ok);
            }
            Err(e) => {
                eprintln!("[meshlink] settings save error: {e}");
                self.state.settings_status = format!("Could not save settings: {e}");
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.state.settings.connections_paused = paused;
        self.engine.send(EngineCommand::SetPaused(paused));
        let label = if paused {
            "Mesh connections paused."
        } else {
            "Mesh connections resumed."
        };
        match self.state.settings.save() {
            Ok(()) => self.state.settings_status = label.to_string(),
            Err(e) => {
                eprintln!("[meshlink] settings save error: {e}");
                self.state.settings_status = format!("Could not save settings: {e}");
            }
        }
        self.state.push_activity(ActivityCategory::Mesh, label);
        self.refresh_tray();
    }

    /// Send phone commands the hands-free bridge produced (`PreferBluetooth`, speaker fallback,
    /// `BluetoothOn`) to the phone that owns the current call, or the preferred phone.
    fn flush_handsfree_commands(&mut self) {
        let cmds = self.handsfree.take_phone_commands();
        if cmds.is_empty() {
            return;
        }
        let target = self
            .state
            .active_call
            .as_ref()
            .filter(|c| c.from != self.state.local_device_id)
            .map(|c| (c.from, c.call_id))
            .or_else(|| self.state.preferred_phone().map(|p| (p.device_id, 0)));
        let Some((to, call_id)) = target else {
            crate::diag::log("hfp", "dropping phone command: no phone connected");
            return;
        };
        for action in cmds {
            crate::diag::log("hfp", &format!("phone command {action:?}"));
            if action == meshlink_proto::msg::CallAction::SpeakerOn {
                if let Some(c) = &mut self.state.active_call {
                    c.phone_speaker = true;
                }
            }
            self.engine.send(EngineCommand::SendCallCommand {
                to,
                cmd: meshlink_proto::msg::CallCommand {
                    call_id,
                    action,
                    sms_text: None,
                },
            });
        }
        if let Some(p) = &self.popup {
            p.request_redraw();
        }
    }

    fn close_popup(&mut self) {
        if let Some(remote) = self.state.remote_screen.take() {
            self.engine.send(EngineCommand::SendScreenControl {
                to: Some(remote.from),
                ctl: ScreenControl {
                    action: ScreenAction::Stop,
                    width: 0,
                    height: 0,
                    fps: 0,
                },
            });
            self.state.screen_status = "Stopped viewing.".into();
            self.refresh_tray();
        }
        // Message history lives only while the Hub is open.
        self.state.sms_inbox = Default::default();
        self.state.file_browser = Default::default();
        self.popup = None;
    }

    /// Ask the browsed device for the open folder (`append` = its next page).
    fn browse_list(&mut self, append: bool) {
        let b = &mut self.state.file_browser;
        if let Some(to) = b.device {
            if let Some(req) = b.begin_list(append) {
                self.engine.send(EngineCommand::RequestFsList { to, req });
            }
        }
    }

    fn generate_qr(&mut self) {
        let addrs = local_lan_addrs(self.state.listen_port);
        match self.engine.start_qr_pairing(addrs) {
            Ok(uri) => {
                if let Ok(term) = render_terminal_qr(&uri) {
                    eprintln!("\n=== MeshLink Pairing QR (valid 120s) ===\n{term}");
                    eprintln!("URI: {}\n", uri.to_uri());
                }
                if let Ok((w, h, rgba)) = render_qr_rgba(&uri, 6) {
                    self.state.active_qr = Some(ActiveQr {
                        uri,
                        rgba_width: w,
                        rgba_height: h,
                        rgba,
                    });
                    self.state.pair_status = "Pairing QR code active for 120 seconds.".into();
                    self.state
                        .push_activity(ActivityCategory::Device, "Generated 120s pairing QR code");
                }
            }
            Err(e) => {
                eprintln!("[meshlink] QR generation failed: {e}");
                self.state.pair_status = format!("QR generation failed: {e}");
            }
        }
    }

    fn recopy_history(&mut self, idx: usize) {
        let Some(item) = self.state.clip_history.get(idx).cloned() else {
            return;
        };
        self.engine.record_echo_hash(item.sha256);
        match item.payload {
            ClipPayload::Text(ref text) => {
                let _ = self.clipboard.write_text(text);
            }
            ClipPayload::Image {
                format, ref bytes, ..
            } => {
                let Ok((png, _, _)) = image_to_png(format, bytes.clone()) else {
                    return;
                };
                self.engine.record_echo_hash(sha256(&png));
                let _ = self.clipboard.write_png(&png);
            }
        }
        // Re-copying an item is an explicit "send this again" to every peer too.
        self.engine.reset_local_guard();
        match item.payload {
            ClipPayload::Text(text) => self.engine.send(EngineCommand::SendClipText(text)),
            ClipPayload::Image { format, bytes, .. } => {
                self.engine
                    .send(EngineCommand::SendClipImage { format, bytes });
            }
        }
        self.state.clipboard_status = "Copied and re-sent to connected peers.".into();
    }

    fn send_clipboard_now(&mut self) {
        let Some(content) = self.clipboard.read_current() else {
            self.state.clipboard_status =
                "Clipboard is empty or marked private (concealed/transient).".into();
            return;
        };
        self.engine.reset_local_guard();
        self.push_local_clip(content, true);
        self.state.clipboard_status = "Sent current clipboard to connected peers.".into();
    }

    fn clear_history(&mut self) {
        self.state.clip_history.clear();
        self.state.clipboard_status = "Clipboard history cleared.".into();
        self.refresh_tray();
    }

    fn persist_peers(&self) {
        if let Ok(bytes) = self.engine.paired_peers().to_bytes() {
            let _ = self.store.save_secret(PEERS_SECRET_NAME, &bytes);
        }
    }

    fn refresh_tray(&self) {
        if let Some(t) = &self.tray {
            t.refresh(&self.state);
        }
    }

    fn handle_local_clip(&mut self, content: ClipboardContent) {
        self.push_local_clip(content, false);
    }

    fn push_local_clip(&mut self, content: ClipboardContent, force_explicit: bool) {
        match &content {
            ClipboardContent::Text(_)
                if !self.state.settings.sync_clipboard_text && !force_explicit =>
            {
                return;
            }
            ClipboardContent::Image { .. }
                if !self.state.settings.sync_clipboard_images && !force_explicit =>
            {
                return;
            }
            _ => {}
        }
        let hash = content.sha256();
        if !force_explicit && self.engine.should_suppress_local_clip(&hash) {
            return;
        }
        let local_id = self.state.local_device_id;
        let local_name = "This computer".to_string();
        self.local_clip_seq = self.local_clip_seq.wrapping_add(1);
        let clip_id = ClipId(u128::MAX - self.local_clip_seq);
        match content {
            ClipboardContent::Text(text) => {
                self.state.clip_history.push(ClipHistoryItem::from_text(
                    clip_id,
                    local_id,
                    local_name,
                    text.clone(),
                ));
                self.engine.send(EngineCommand::SendClipText(text));
                self.state
                    .push_activity(ActivityCategory::Clipboard, "Sent clipboard text to mesh");
            }
            ClipboardContent::Image { format, bytes } => {
                let (w, h) = match format {
                    ImageFormat::Png => meshlink_engine::png_dimensions(&bytes).unwrap_or((0, 0)),
                    ImageFormat::Jpeg => meshlink_engine::jpeg_dimensions(&bytes).unwrap_or((0, 0)),
                    _ => (0, 0),
                };
                self.state.clip_history.push(ClipHistoryItem::from_image(
                    clip_id,
                    local_id,
                    local_name,
                    format,
                    w,
                    h,
                    bytes.clone(),
                ));
                self.engine
                    .send(EngineCommand::SendClipImage { format, bytes });
                self.state.push_activity(
                    ActivityCategory::Clipboard,
                    format!("Sent clipboard image ({w}×{h}) to mesh"),
                );
            }
        }
        self.refresh_tray();
        if let Some(p) = &self.popup {
            p.request_redraw();
        }
    }

    fn trigger_ble_hotspot(&mut self) {
        if let Some(phone) = self.state.preferred_phone().cloned() {
            self.state.hotspot_status =
                format!("Asking {} over LAN to start its hotspot…", phone.name);
            self.state.push_activity(
                ActivityCategory::Hotspot,
                format!("Requested hotspot over LAN from {}", phone.name),
            );
            self.engine.send(EngineCommand::SendHotspotCmd {
                to: phone.device_id,
                cmd: HotspotWakeCommand {
                    action: HotspotAction::Start,
                    mode: HotspotMode::P2pGroup,
                },
            });
            return;
        }
        let peers = self.engine.paired_peers();
        let phone = peers
            .iter()
            .find(|p| p.platform == Platform::AndroidPhone)
            .or_else(|| peers.iter().next());
        let Some(phone) = phone else {
            self.state.hotspot_status = "No paired phone found — pair your phone first.".into();
            return;
        };
        self.state.hotspot_status = format!("Phone not on LAN — scanning BLE for {}…", phone.name);
        self.state.push_activity(
            ActivityCategory::Hotspot,
            format!("Started BLE hotspot wake for {}", phone.name),
        );
        let _ = self.tokio_tx.send(BgTask::BleHotspotWake {
            local_id: self.state.local_device_id,
            phone_id: phone.device_id,
            pair_key: phone.pair_key,
            engine: self.engine.clone(),
        });
    }

    fn start_screen_share(&mut self) {
        self.state.pending_screen_request = None;
        self.state.screen_status = "Sharing your screen (~5 FPS)…".into();
        let err_proxy = self.proxy.clone();
        self.screen_sharer.start(self.engine.clone(), move |err| {
            let _ = err_proxy.send_event(UserEvent::ScreenError(err));
        });
        self.state.sharing_screen = self.screen_sharer.is_sharing();
        self.state
            .push_activity(ActivityCategory::Screen, "Started sharing local screen");
        self.refresh_tray();
    }

    fn stop_screen_share(&mut self) {
        self.screen_sharer.stop();
        self.state.sharing_screen = self.screen_sharer.is_sharing();
        self.state.screen_status = "Screen sharing stopped.".into();
        self.state
            .push_activity(ActivityCategory::Screen, "Stopped sharing local screen");
        self.refresh_tray();
    }

    fn peer_display_name(&self, id: meshlink_proto::DeviceId) -> String {
        self.state.peer_identity(id).0
    }

    fn shutdown_and_exit(&mut self, event_loop: &ActiveEventLoop, restart: bool) {
        self.restart_requested = restart;
        self.ringer.stop();
        self.screen_sharer.stop();
        self.engine.send(EngineCommand::Shutdown);
        self.state.remote_screen = None;
        self.popup = None;
        self.tray = None;
        event_loop.exit();
    }

    fn handle_ui_action(&mut self, event_loop: &ActiveEventLoop, action: UiAction) {
        match action {
            UiAction::Navigate(tab) => {
                self.state.active_tab = tab;
            }
            UiAction::RecopyHistory(i) => self.recopy_history(i),
            UiAction::ClearHistory => self.clear_history(),
            UiAction::SendClipboardNow => self.send_clipboard_now(),
            UiAction::CopyText(text) => {
                self.engine.record_echo_hash(sha256(text.as_bytes()));
                let _ = self.clipboard.write_text(&text);
            }
            UiAction::PasteIntoDialer => {
                if let Some(ClipboardContent::Text(txt)) = self.clipboard.read_current() {
                    let filtered: String = txt
                        .chars()
                        .filter(|c| {
                            c.is_ascii_digit()
                                || matches!(c, '+' | '*' | '#' | '-' | ' ' | '(' | ')')
                        })
                        .take(32)
                        .collect();
                    if !filtered.is_empty() {
                        self.state.dial_input = filtered;
                    }
                }
            }
            UiAction::GenerateQr => self.generate_qr(),
            UiAction::PairWithUri(raw) => match PairingUri::parse(&raw) {
                Ok(uri) => {
                    self.state.pair_status = format!(
                        "Connecting to {} to complete pairing…",
                        uri.device_id.short()
                    );
                    self.state.pair_uri_input.clear();
                    self.state
                        .push_activity(ActivityCategory::Device, "Initiated pairing via URI");
                    self.engine.send(EngineCommand::PairWithUri(uri));
                }
                Err(e) => {
                    self.state.pair_status = format!("Invalid pairing URI: {e}");
                }
            },
            UiAction::DisconnectPeer(id) => {
                let name = self.peer_display_name(id);
                self.engine.send(EngineCommand::DisconnectPeer(id));
                self.state
                    .push_activity(ActivityCategory::Device, format!("Disconnected {name}"));
            }
            UiAction::RemovePeer(id) => {
                // Let `EngineEvent::PeerRemoved` be the single source of truth for persisting
                // `PeerTable` after the engine removes it, updating UI state, and logging once.
                self.engine.send(EngineCommand::RemovePeer(id));
            }
            UiAction::TurnOnHotspot => self.trigger_ble_hotspot(),
            UiAction::JoinHotspot => {
                if let Some(creds) = self.state.hotspot_creds.clone() {
                    self.state.hotspot_status = format!("Joining {}…", creds.ssid);
                    let _ = self.tokio_tx.send(BgTask::JoinHotspot {
                        creds,
                        engine: self.engine.clone(),
                    });
                }
            }
            UiAction::CopyHotspotPass => {
                if let Some(creds) = &self.state.hotspot_creds {
                    self.engine
                        .record_echo_hash(sha256(creds.passphrase.as_bytes()));
                    let _ = self.clipboard.write_text(&creds.passphrase);
                    self.state.hotspot_status =
                        format!("Password copied for {} ({})", creds.ssid, creds.go_ip);
                }
            }
            UiAction::StopHotspot => {
                if let Some(creds) = self.state.hotspot_creds.take() {
                    self.engine.send(EngineCommand::SendHotspotCmd {
                        to: creds.phone_id,
                        cmd: HotspotWakeCommand {
                            action: HotspotAction::Stop,
                            mode: HotspotMode::P2pGroup,
                        },
                    });
                }
                self.state.hotspot_status = "Hotspot stopped.".into();
                self.state
                    .push_activity(ActivityCategory::Hotspot, "Stopped phone hotspot");
            }
            UiAction::RingPeer(id) => {
                let name = self.peer_display_name(id);
                self.engine.send(EngineCommand::SendRing {
                    to: id,
                    start: true,
                });
                self.state
                    .push_activity(ActivityCategory::Device, format!("Ringing {name}"));
            }
            UiAction::StopRingPeer(id) => {
                let name = self.peer_display_name(id);
                self.engine.send(EngineCommand::SendRing {
                    to: id,
                    start: false,
                });
                self.state
                    .push_activity(ActivityCategory::Device, format!("Stopped ringing {name}"));
            }
            UiAction::StopLocalRing => {
                self.ringer.stop();
                self.state.ringing_from = None;
            }
            UiAction::SelectPhone(id) => {
                self.state.selected_phone_id = Some(id);
                if let Some(phone) = self.state.preferred_phone().cloned() {
                    self.handsfree
                        .sync_candidates(&phone.name, &mut self.state.handsfree);
                }
            }
            UiAction::SendCallCommand { to, cmd } => {
                self.ringer.stop();
                let act = cmd.action;
                self.engine.send(EngineCommand::SendCallCommand { to, cmd });
                match act {
                    meshlink_proto::msg::CallAction::HangUp => {
                        self.handsfree.on_hang_up();
                    }
                    meshlink_proto::msg::CallAction::SpeakerOn => {
                        if let Some(c) = &mut self.state.active_call {
                            c.phone_speaker = true;
                        }
                    }
                    meshlink_proto::msg::CallAction::SpeakerOff => {
                        if let Some(c) = &mut self.state.active_call {
                            c.phone_speaker = false;
                        }
                    }
                    meshlink_proto::msg::CallAction::MuteOn => {
                        if let Some(c) = &mut self.state.active_call {
                            c.phone_muted = true;
                        }
                    }
                    meshlink_proto::msg::CallAction::MuteOff => {
                        if let Some(c) = &mut self.state.active_call {
                            c.phone_muted = false;
                        }
                    }
                    _ => {}
                }
            }
            UiAction::AnswerCall(to, call_id) => {
                // Non-optimistic: enter Answering until phone confirms CallState::OffHook.
                self.ringer.stop();
                if let Some(c) = &mut self.state.active_call {
                    c.answered_here = true;
                    c.phone_speaker = true;
                    c.phone_muted = false;
                    c.phase = CallUiPhase::Answering;
                }
                // Tell the phone Bluetooth audio is coming so it doesn't force its speaker.
                if self.handsfree.will_try_bluetooth(&self.state.handsfree) {
                    self.engine.send(EngineCommand::SendCallCommand {
                        to,
                        cmd: meshlink_proto::msg::CallCommand {
                            call_id,
                            action: meshlink_proto::msg::CallAction::PreferBluetooth,
                            sms_text: None,
                        },
                    });
                }
                self.engine.send(EngineCommand::SendCallCommand {
                    to,
                    cmd: meshlink_proto::msg::CallCommand {
                        call_id,
                        action: meshlink_proto::msg::CallAction::Answer,
                        sms_text: None,
                    },
                });
                // Also answer in-band over Bluetooth so the phone routes voice audio here.
                self.handsfree.on_answer_here(&mut self.state.handsfree);
                self.state.push_activity(
                    ActivityCategory::Call,
                    "Answer requested — waiting for phone",
                );
                self.refresh_tray();
            }
            UiAction::DialNumber(number) => {
                if let Some(phone) = self.state.preferred_phone().cloned() {
                    let matched_name = self
                        .state
                        .contacts
                        .iter()
                        .find(|c| {
                            crate::ui::dialer::normalize_digits(c.number.as_str())
                                == crate::ui::dialer::normalize_digits(&number)
                        })
                        .map(|c| c.name.as_str().to_owned());
                    self.state.dial_status = format!("Dialing via {}…", phone.name);
                    self.state.active_call = Some(ActiveCall {
                        from: phone.device_id,
                        from_name: phone.name.clone(),
                        call_id: 0,
                        phase: CallUiPhase::Dialing,
                        number: Some(number.clone()),
                        contact_name: matched_name,
                        answered_here: true,
                        phone_speaker: true,
                        phone_muted: false,
                        started_at: Instant::now(),
                    });
                    if self.handsfree.will_try_bluetooth(&self.state.handsfree) {
                        self.engine.send(EngineCommand::SendCallCommand {
                            to: phone.device_id,
                            cmd: meshlink_proto::msg::CallCommand {
                                call_id: 0,
                                action: meshlink_proto::msg::CallAction::PreferBluetooth,
                                sms_text: None,
                            },
                        });
                    }
                    self.handsfree
                        .on_dial_here(&phone.name, &mut self.state.handsfree);
                    self.engine.send(EngineCommand::SendDial {
                        to: phone.device_id,
                        cmd: DialCommand {
                            number: BStr::truncated(&number),
                            sim_slot: None,
                        },
                    });
                    self.state.push_activity(
                        ActivityCategory::Call,
                        format!("Outgoing call requested on {}", phone.name),
                    );
                    self.refresh_tray();
                } else {
                    self.state.dial_status = "No Android Phone connected on LAN.".into();
                    self.state.active_call = Some(ActiveCall {
                        from: self.state.local_device_id,
                        from_name: "Offline".into(),
                        call_id: 0,
                        phase: CallUiPhase::Failed("No Android Phone connected on LAN.".into()),
                        number: Some(number),
                        contact_name: None,
                        answered_here: false,
                        phone_speaker: false,
                        phone_muted: false,
                        started_at: Instant::now(),
                    });
                }
            }
            UiAction::SyncPhoneData => {
                if let Some(phone) = self.state.preferred_phone().cloned() {
                    let to = phone.device_id;
                    self.state.dial_status =
                        format!("Syncing contacts & recents from {}…", phone.name);
                    self.state.contacts.clear();
                    self.state.call_log.clear();
                    self.engine.send(EngineCommand::RequestContacts {
                        to,
                        req: ContactsReq {
                            offset: 0,
                            limit: 200,
                        },
                    });
                    self.engine.send(EngineCommand::RequestCallLog {
                        to,
                        req: CallLogReq {
                            before_unix_ms: None,
                            limit: 50,
                        },
                    });
                }
            }
            UiAction::LoadSmsThreads { refresh } => {
                if let Some(phone) = self.state.preferred_phone().cloned() {
                    let inbox = &mut self.state.sms_inbox;
                    if refresh || inbox.phone != Some(phone.device_id) {
                        inbox.threads.clear();
                        inbox.threads_more = false;
                    }
                    inbox.phone = Some(phone.device_id);
                    inbox.requested = true;
                    inbox.loading_threads = true;
                    let offset = u32::try_from(inbox.threads.len()).unwrap_or(u32::MAX);
                    self.engine.send(EngineCommand::RequestSmsThreads {
                        to: phone.device_id,
                        req: SmsThreadsReq { offset, limit: 50 },
                    });
                }
            }
            UiAction::OpenSmsThread(thread_id) => {
                let inbox = &mut self.state.sms_inbox;
                inbox.compose_to = None;
                if inbox.selected != Some(thread_id) {
                    inbox.messages.clear();
                    inbox.draft.clear();
                }
                inbox.selected = Some(thread_id);
                inbox.messages_more = false;
                inbox.loading_older = false;
                if let Some(t) = inbox.threads.iter_mut().find(|t| t.thread_id == thread_id) {
                    t.unread = 0;
                }
                if let Some(phone) = inbox.phone {
                    inbox.loading_messages = true;
                    self.engine.send(EngineCommand::RequestSmsMsgs {
                        to: phone,
                        req: SmsMsgsReq {
                            thread_id,
                            before_unix_ms: None,
                            limit: 60,
                        },
                    });
                }
            }
            UiAction::LoadOlderSms => {
                let inbox = &mut self.state.sms_inbox;
                if let (Some(phone), Some(thread_id), Some(oldest)) =
                    (inbox.phone, inbox.selected, inbox.messages.first())
                {
                    inbox.loading_messages = true;
                    inbox.loading_older = true;
                    self.engine.send(EngineCommand::RequestSmsMsgs {
                        to: phone,
                        req: SmsMsgsReq {
                            thread_id,
                            before_unix_ms: Some(oldest.when_unix_ms),
                            limit: 60,
                        },
                    });
                }
            }
            UiAction::SendSms { to, cmd } => {
                // Show the message in the open conversation right away; the phone's copy
                // replaces it the next time the conversation is loaded.
                if let Some(thread_id) = cmd.thread_id {
                    let echo = SmsMessage {
                        id: 0,
                        thread_id,
                        address: cmd.address.clone(),
                        body: cmd.body.clone(),
                        when_unix_ms: now_unix_ms(),
                        outgoing: true,
                        read: true,
                    };
                    self.state.sms_inbox.apply_live_message(&echo, None);
                }
                let device_name = self.peer_display_name(to);
                let addr = cmd.address.as_str().to_owned();
                let body = cmd.body.as_str().to_owned();
                let contact_name = self
                    .state
                    .contacts
                    .iter()
                    .find(|c| {
                        crate::ui::dialer::normalize_digits(c.number.as_str())
                            == crate::ui::dialer::normalize_digits(&addr)
                    })
                    .map(|c| c.name.as_str().to_owned());
                self.engine.send(EngineCommand::SendSms { to, cmd });
                self.state.push_sms_history(SmsHistoryEntry {
                    device_name: device_name.clone(),
                    address: addr,
                    contact_name,
                    body,
                    outgoing: true,
                    when_unix_ms: now_unix_ms(),
                });
                self.state.dial_status = format!("SMS queued via {device_name}.");
                self.state.push_activity(
                    ActivityCategory::Sms,
                    format!("Sent SMS request via {device_name}"),
                );
            }
            UiAction::SendNotifAction { to, action } => {
                let device_name = self.peer_display_name(to);
                let is_reply = action.reply.is_some();
                self.engine
                    .send(EngineCommand::SendNotifAction { to, action });
                self.state.notif_status = if is_reply {
                    format!("Reply sent to {device_name}.")
                } else {
                    format!("Action sent to {device_name}.")
                };
                self.state.push_activity(
                    ActivityCategory::Notification,
                    format!("Sent notification action to {device_name}"),
                );
            }
            UiAction::CopyOtp(code) => {
                self.engine.record_echo_hash(sha256(code.as_bytes()));
                let _ = self.clipboard.write_text(&code);
                self.state.notif_status = "OTP copied to clipboard.".into();
                self.state.push_activity(
                    ActivityCategory::Notification,
                    "Copied OTP code to local clipboard",
                );
            }
            UiAction::DismissNotif { to, key } => {
                self.state.remove_notif(Some(to), &key);
                platform::withdraw_app_notification(&notif_banner_id(to, &key));
                self.engine.send(EngineCommand::SendNotifRemoved {
                    to,
                    removed: NotifRemoved {
                        key: BStr::truncated(&key),
                    },
                });
                self.refresh_tray();
            }
            UiAction::ClearAllNotifs => {
                let items: Vec<_> = self
                    .state
                    .notifications
                    .drain(..)
                    .map(|n| (n.from_id, n.key))
                    .collect();
                for (to, key) in items {
                    platform::withdraw_app_notification(&notif_banner_id(to, &key));
                    self.engine.send(EngineCommand::SendNotifRemoved {
                        to,
                        removed: NotifRemoved {
                            key: BStr::truncated(&key),
                        },
                    });
                }
                self.state.notif_status = "All notifications dismissed.".into();
                self.refresh_tray();
            }
            UiAction::ClearActivity => {
                self.state.activity.clear();
            }
            UiAction::SetMotionStyle(style) => {
                self.state.board.motion = style;
                ui::motion::set_style(style);
                if let Err(e) = self.state.board.save() {
                    eprintln!("[meshlink] widgets save error: {e}");
                }
                self.state.settings_status = format!("Animations set to {}.", style.label());
            }
            UiAction::SaveWidgetBoard => {
                ui::motion::set_style(self.state.board.motion);
                if let Err(e) = self.state.board.save() {
                    eprintln!("[meshlink] widgets save error: {e}");
                }
            }
            UiAction::StartScreenShare => self.start_screen_share(),
            UiAction::StopScreenShare => self.stop_screen_share(),
            UiAction::IgnoreScreenRequest => {
                self.state.pending_screen_request = None;
                self.state.screen_status = "Screen share request ignored.".into();
                self.refresh_tray();
            }
            UiAction::RequestPeerScreen(id) => {
                let who = self.peer_display_name(id);
                self.state.screen_status = format!("Requested screen from {who}…");
                self.state.active_tab = PopupTab::ScreenSharing;
                self.engine.send(EngineCommand::SendScreenControl {
                    to: Some(id),
                    ctl: ScreenControl {
                        action: ScreenAction::RequestStart,
                        width: 0,
                        height: 0,
                        fps: 5,
                    },
                });
                self.state.push_activity(
                    ActivityCategory::Screen,
                    format!("Requested screen share from {who}"),
                );
            }
            UiAction::StopViewingScreen => {
                if let Some(remote) = self.state.remote_screen.take() {
                    self.engine.send(EngineCommand::SendScreenControl {
                        to: Some(remote.from),
                        ctl: ScreenControl {
                            action: ScreenAction::Stop,
                            width: 0,
                            height: 0,
                            fps: 0,
                        },
                    });
                }
                self.state.screen_status = "Stopped viewing.".into();
                self.refresh_tray();
            }
            UiAction::SetFileTarget(t) => self.state.file_target = t,
            UiAction::PickAndSendFiles => {
                let files = platform::pick_files();
                if !files.is_empty() {
                    let count = files.len();
                    for path in files {
                        self.engine.send(EngineCommand::SendFile {
                            to: self.state.file_target,
                            path,
                        });
                    }
                    self.state.active_tab = PopupTab::FileTransfers;
                    self.state.push_activity(
                        ActivityCategory::File,
                        format!("Queued {count} file(s) for transfer"),
                    );
                }
            }
            UiAction::BrowseDevice(id) => {
                let b = &mut self.state.file_browser;
                b.device = Some(id);
                b.stack.clear();
                b.status.clear();
                self.browse_list(false);
            }
            UiAction::BrowseOpen(path, name) => {
                self.state.file_browser.stack.push((path, name));
                self.browse_list(false);
            }
            UiAction::BrowseUp(depth) => {
                self.state.file_browser.stack.truncate(depth);
                self.browse_list(false);
            }
            UiAction::BrowseMore => self.browse_list(true),
            UiAction::BrowseDownload(path) => {
                let b = &mut self.state.file_browser;
                if let (Some(to), Ok(path)) = (b.device, meshlink_proto::BStr::new(path)) {
                    b.get_id = b.get_id.wrapping_add(1);
                    b.status = "Download requested. See File Transfers for progress.".into();
                    let req = FsGet {
                        request_id: GET_ID_BIT | b.get_id,
                        path,
                    };
                    self.engine.send(EngineCommand::RequestFsFile { to, req });
                }
            }
            UiAction::BrowseThumb(to, path) => {
                self.state.file_browser.thumbs_asked.insert(path.clone());
                if let Ok(path) = meshlink_proto::BStr::new(path) {
                    let req = FsThumbReq { path };
                    self.engine.send(EngineCommand::RequestFsThumb { to, req });
                }
            }
            UiAction::SetShareFiles(on) => {
                self.state.settings.share_files = on;
                self.save_settings(if on {
                    "Paired devices can now browse this computer's personal folders."
                } else {
                    "File sharing turned off."
                });
            }
            UiAction::OpenDownloads => open_in_file_manager(&self.state.download_dir, false),
            UiAction::OpenFile(p) => open_in_file_manager(&p, false),
            UiAction::RevealFile(p) => open_in_file_manager(&p, true),
            UiAction::ClearTransfers => {
                self.state
                    .transfers
                    .retain(|t| t.status == TransferStatus::Active);
                self.refresh_tray();
            }
            UiAction::HandsFree(action) => {
                self.handsfree
                    .handle_action(action, &mut self.state.handsfree);
            }
            UiAction::DismissCall => {
                self.ringer.stop();
                self.handsfree.on_call_ended(&mut self.state.handsfree);
                self.state.active_call = None;
                self.refresh_tray();
            }
            UiAction::DismissSms => {
                self.state.active_sms = None;
                self.refresh_tray();
            }
            // Settings actions
            UiAction::SetTheme(mode) => {
                self.state.settings.theme = mode;
                self.save_settings(&format!("Theme set to {}.", mode.label()));
            }
            UiAction::SetShowMenuBarIcon(show) => {
                self.state.settings.show_menubar_icon = show;
                if let Some(t) = &self.tray {
                    t.set_visible(show);
                }
                // macOS: never leave MeshLink with neither a menu-bar icon nor a Dock icon.
                let dock_forced =
                    cfg!(target_os = "macos") && !show && !self.state.settings.show_in_dock;
                if dock_forced {
                    self.state.settings.show_in_dock = true;
                    platform::set_show_in_dock(true);
                }
                self.save_settings(if show {
                    "Menu bar / tray icon shown."
                } else if dock_forced {
                    "Menu bar icon hidden — Dock icon turned on so MeshLink stays reachable."
                } else {
                    "Menu bar / tray icon hidden."
                });
                self.refresh_tray();
            }
            UiAction::SetShowInDock(show) => {
                self.state.settings.show_in_dock = show;
                platform::set_show_in_dock(show);
                let bar_forced = !show && !self.state.settings.show_menubar_icon;
                if bar_forced {
                    self.state.settings.show_menubar_icon = true;
                    if let Some(t) = &self.tray {
                        t.set_visible(true);
                    }
                }
                self.save_settings(if show {
                    "Dock icon enabled."
                } else if bar_forced {
                    "Dock icon hidden — menu bar icon turned on so MeshLink stays reachable."
                } else {
                    "Dock icon hidden (menu-bar accessory mode)."
                });
                self.refresh_tray();
            }
            UiAction::SetStartAtLogin(enabled) => match autostart::set_enabled(enabled) {
                Ok(()) => {
                    self.state.settings.start_at_login = enabled;
                    self.save_settings(if enabled {
                        "Start at Login enabled."
                    } else {
                        "Start at Login disabled."
                    });
                }
                Err(e) => {
                    self.state.settings_status = format!("Start at Login error: {e}");
                }
            },
            UiAction::SetSyncClipboardText(enabled) => {
                self.state.settings.sync_clipboard_text = enabled;
                self.save_settings(if enabled {
                    "Clipboard text sync enabled."
                } else {
                    "Clipboard text sync paused."
                });
            }
            UiAction::SetSyncClipboardImages(enabled) => {
                self.state.settings.sync_clipboard_images = enabled;
                self.save_settings(if enabled {
                    "Clipboard image sync enabled."
                } else {
                    "Clipboard image sync paused."
                });
            }
            UiAction::SetMirrorNotifications(enabled) => {
                self.state.settings.mirror_notifications = enabled;
                self.save_settings(if enabled {
                    "Phone notification mirroring enabled."
                } else {
                    "Phone notification mirroring muted."
                });
            }
            UiAction::SetPlayRingSound(enabled) => {
                self.state.settings.play_ring_sound = enabled;
                if !enabled {
                    self.ringer.stop();
                }
                self.save_settings(if enabled {
                    "Ring sound enabled."
                } else {
                    "Ring sound muted."
                });
            }
            UiAction::SetPaused(paused) => {
                self.set_paused(paused);
            }
            UiAction::OpenOsSettings(pane) => {
                platform::open_system_settings_pane(pane);
            }
            UiAction::RestartApp => {
                self.shutdown_and_exit(event_loop, true);
                return;
            }
            UiAction::QuitApp => {
                self.shutdown_and_exit(event_loop, false);
                return;
            }
            UiAction::CloseWindow => {
                // Destroy GL context + window, stop any remote screen stream, and release frame
                // buffer so idle RAM stays ≤ 15 MB (AGENTS.md §1 & §2).
                self.close_popup();
            }
        }
        if let Some(p) = &self.popup {
            p.request_redraw();
        }
    }
}

impl ApplicationHandler<UserEvent> for DesktopApp {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.flush_handsfree_commands();
        // Drive Hub animations/timers only while egui asked for a frame; otherwise sleep until
        // the next OS event (no polling while idle — AGENTS.md §1).
        match self
            .popup
            .as_mut()
            .and_then(|p| p.repaint_deadline().map(|d| (p, d)))
        {
            Some((popup, deadline)) if deadline <= std::time::Instant::now() => {
                popup.fire_repaint();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Some((_, deadline)) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        // Apply persisted Dock visibility policy on main thread.
        platform::set_show_in_dock(self.state.settings.show_in_dock);

        if self.tray.is_none() {
            let tray_proxy = self.proxy.clone();
            let on_action: Arc<dyn Fn(TrayAction) + Send + Sync> = Arc::new(move |action| {
                let _ = tray_proxy.send_event(UserEvent::Tray(action));
            });
            let snapshot = MenuSnapshot::from_state(&self.state);
            let visible = self.state.settings.show_menubar_icon;
            match TrayController::new(snapshot, visible, on_action) {
                Ok(t) => self.tray = Some(t),
                Err(e) => eprintln!("[meshlink] tray/menubar init warning: {e}"),
            }
        }
        if self._reopen_guard.is_none() {
            let reopen_proxy = self.proxy.clone();
            self._reopen_guard = Some(platform::install_reopen_handler(Box::new(move || {
                let _ = reopen_proxy.send_event(UserEvent::Tray(TrayAction::OpenHub));
            })));
        }
        if self._wake_guard.is_none() {
            let wake_proxy = self.proxy.clone();
            self._wake_guard = Some(platform::install_wake_observer(Box::new(move || {
                let _ = wake_proxy.send_event(UserEvent::SystemWoke);
            })));
        }
        if self.open_qr_on_start {
            self.open_qr_on_start = false;
            self.open_hub_on_start = false;
            self.generate_qr();
            self.open_popup(event_loop, PopupTab::Devices);
        } else if self.open_hub_on_start {
            self.open_hub_on_start = false;
            self.open_popup(event_loop, PopupTab::Overview);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            // Secrets are loaded exactly once, before this app exists (a Retry that races a
            // successful load is simply ignored).
            UserEvent::SecretsLoaded(_) => {}
            UserEvent::DiagnoseMenuBar => {
                if let Some(t) = &self.tray {
                    t.diagnose("1s_event_loop");
                }
            }
            UserEvent::HandsFree(ev) => {
                self.handsfree.handle_event(ev, &mut self.state.handsfree);
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            UserEvent::SystemWoke => {
                self.engine.send(EngineCommand::NetworkChanged);
                self.state.push_activity(
                    ActivityCategory::Mesh,
                    "System woke from sleep — probing LAN peers",
                );
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            UserEvent::Tray(action) => match action {
                TrayAction::OpenHub => self.open_popup(event_loop, PopupTab::Overview),
                TrayAction::OpenDevices => self.open_popup(event_loop, PopupTab::Devices),
                TrayAction::OpenNotifications => {
                    self.open_popup(event_loop, PopupTab::Notifications)
                }
                TrayAction::OpenMessages => self.open_popup(event_loop, PopupTab::Messages),
                TrayAction::OpenCallSms => self.open_popup(event_loop, PopupTab::CallsMessages),
                TrayAction::OpenScreen => self.open_popup(event_loop, PopupTab::ScreenSharing),
                TrayAction::OpenFiles => self.open_popup(event_loop, PopupTab::FileTransfers),
                TrayAction::OpenSettings => self.open_popup(event_loop, PopupTab::Settings),
                TrayAction::ShowQrPairing => {
                    self.generate_qr();
                    self.open_popup(event_loop, PopupTab::Devices);
                }
                TrayAction::RingPeer(id) => {
                    self.handle_ui_action(event_loop, UiAction::RingPeer(id));
                }
                TrayAction::DisconnectPeer(id) => {
                    self.handle_ui_action(event_loop, UiAction::DisconnectPeer(id));
                }
                TrayAction::TogglePause => {
                    self.set_paused(!self.state.settings.connections_paused);
                    if let Some(p) = &self.popup {
                        p.request_redraw();
                    }
                }
                TrayAction::ToggleDockIcon => {
                    let show = !self.state.settings.show_in_dock;
                    self.handle_ui_action(event_loop, UiAction::SetShowInDock(show));
                }
                // Only meaningful while starting up; secure storage is already unlocked here.
                TrayAction::RetryStartup => {}
                TrayAction::Restart => self.shutdown_and_exit(event_loop, true),
                TrayAction::Quit => self.shutdown_and_exit(event_loop, false),
            },
            UserEvent::LocalClip(content) => self.handle_local_clip(content),
            UserEvent::ScreenError(err) => {
                self.screen_sharer.stop();
                self.state.sharing_screen = false;
                self.state.screen_status = err;
                self.refresh_tray();
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            UserEvent::HotspotResult(res) => {
                self.state.hotspot_status = match res {
                    Ok(msg) => msg,
                    Err(err) => err,
                };
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            UserEvent::HotspotCreds(creds) => {
                self.state.hotspot_creds = Some(creds);
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            UserEvent::Engine(ev) => {
                match ev {
                    EngineEvent::Listening(addr) => {
                        self.state.listen_port = addr.port();
                        self.state.push_activity(
                            ActivityCategory::Mesh,
                            format!("Listening on LAN port {}", addr.port()),
                        );
                        let caps = meshlink_proto::msg::Caps(
                            meshlink_proto::msg::Caps::CLIP_TEXT
                                | meshlink_proto::msg::Caps::CLIP_IMAGE
                                | meshlink_proto::msg::Caps::BLE_WAKE
                                | meshlink_proto::msg::Caps::FILES
                                | meshlink_proto::msg::Caps::NOTIFICATIONS
                                | meshlink_proto::msg::Caps::WEBP
                                | meshlink_proto::msg::Caps::ZSTD,
                        );
                        match Discovery::start(
                            self.state.local_device_id,
                            addr.port(),
                            caps,
                            self.engine.clone(),
                        ) {
                            Ok(d) => self._discovery = Some(d),
                            Err(e) => eprintln!("[meshlink] mDNS warning: {e}"),
                        }
                        self.refresh_tray();
                    }
                    EngineEvent::PeerConnected(info) => {
                        let is_phone = info.platform == Platform::AndroidPhone;
                        let peer_id = info.device_id;
                        let peer_name = info.name.clone();
                        self.state.record_peer_connected(info);
                        self.persist_peers();
                        self.state.push_activity(
                            ActivityCategory::Device,
                            format!("{peer_name} connected"),
                        );
                        self.refresh_tray();
                        if is_phone {
                            self.handsfree
                                .sync_candidates(&peer_name, &mut self.state.handsfree);
                            self.state.contacts.clear();
                            self.state.call_log.clear();
                            self.engine.send(EngineCommand::RequestContacts {
                                to: peer_id,
                                req: ContactsReq {
                                    offset: 0,
                                    limit: 200,
                                },
                            });
                            self.engine.send(EngineCommand::RequestCallLog {
                                to: peer_id,
                                req: CallLogReq {
                                    before_unix_ms: None,
                                    limit: 50,
                                },
                            });
                        }
                    }
                    EngineEvent::PeerDisconnected(id) => {
                        let peer_name = self.peer_display_name(id);
                        self.state.record_peer_disconnected(id);
                        if self
                            .state
                            .remote_screen
                            .as_ref()
                            .is_some_and(|r| r.from == id)
                        {
                            self.state.remote_screen = None;
                            self.state.screen_status = "Sharer disconnected.".into();
                        }
                        if self
                            .state
                            .pending_screen_request
                            .as_ref()
                            .is_some_and(|(from, _)| *from == id)
                        {
                            self.state.pending_screen_request = None;
                        }
                        self.state.push_activity(
                            ActivityCategory::Device,
                            format!("{peer_name} disconnected"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::Paired(peer) => {
                        let name = peer.name.clone();
                        self.state.record_paired(&peer);
                        self.persist_peers();
                        self.state.active_qr = None;
                        self.state.pair_status = format!("Paired with {name}.");
                        self.state
                            .push_activity(ActivityCategory::Device, format!("Paired with {name}"));
                        self.refresh_tray();
                    }
                    EngineEvent::PeerRemoved(id) => {
                        let name = self.peer_display_name(id);
                        self.state.record_peer_removed(id);
                        self.persist_peers();
                        self.state.push_activity(
                            ActivityCategory::Device,
                            format!("Unpaired device {name}"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::PausedChanged(paused) => {
                        self.state.settings.connections_paused = paused;
                        self.refresh_tray();
                    }
                    EngineEvent::ClipTextReceived {
                        from,
                        from_name,
                        meta,
                        text,
                    } => {
                        if self.state.settings.sync_clipboard_text {
                            let _ = self.clipboard.write_text(&text);
                            self.state.clip_history.push(ClipHistoryItem::from_text(
                                meta.clip_id,
                                from,
                                from_name.clone(),
                                text,
                            ));
                            self.state.push_activity(
                                ActivityCategory::Clipboard,
                                format!("Received clipboard text from {from_name}"),
                            );
                            self.refresh_tray();
                        }
                    }
                    EngineEvent::ClipImageReceived {
                        from,
                        from_name,
                        meta,
                        format,
                        width,
                        height,
                        bytes,
                        ..
                    } => {
                        if self.state.settings.sync_clipboard_images {
                            let Ok((png_bytes, w, h)) = image_to_png(format, bytes) else {
                                return;
                            };
                            let (width, height) = if width == 0 || height == 0 {
                                (w, h)
                            } else {
                                (width, height)
                            };
                            self.engine.record_echo_hash(sha256(&png_bytes));
                            let _ = self.clipboard.write_png(&png_bytes);
                            self.state.clip_history.push(ClipHistoryItem::from_image(
                                meta.clip_id,
                                from,
                                from_name.clone(),
                                ImageFormat::Png,
                                width,
                                height,
                                png_bytes,
                            ));
                            self.state.push_activity(
                                ActivityCategory::Clipboard,
                                format!(
                                    "Received clipboard image ({width}×{height}) from {from_name}"
                                ),
                            );
                            self.refresh_tray();
                        }
                    }
                    EngineEvent::CallEventReceived { from, event } => {
                        let from_name = self.peer_display_name(from);
                        let existing_owns = self.state.active_call.as_ref().is_some_and(|c| {
                            c.from == from
                                && (c.answered_here
                                    || matches!(
                                        c.phase,
                                        CallUiPhase::Answering | CallUiPhase::Dialing
                                    ))
                                && (c.call_id == event.call_id || c.call_id == 0)
                        });
                        match event.state {
                            CallState::Ringing => {
                                self.state.active_call = Some(ActiveCall {
                                    from,
                                    from_name: from_name.clone(),
                                    call_id: event.call_id,
                                    phase: CallUiPhase::Ringing,
                                    number: event.number.map(|s| s.into_string()),
                                    contact_name: event.contact_name.map(|s| s.into_string()),
                                    answered_here: false,
                                    phone_speaker: false,
                                    phone_muted: false,
                                    started_at: Instant::now(),
                                });
                                if self.state.settings.play_ring_sound {
                                    self.ringer.start(Duration::from_secs(20));
                                }
                                // Pre-connect Bluetooth hands-free so answering here loses no audio.
                                self.handsfree
                                    .on_ringing(&from_name, &mut self.state.handsfree);
                                self.state.push_activity(
                                    ActivityCategory::Call,
                                    format!("Incoming call on {from_name}"),
                                );
                                self.open_popup(event_loop, PopupTab::CallsMessages);
                            }
                            CallState::OffHook if existing_owns => {
                                self.ringer.stop();
                                self.handsfree.on_offhook(true, &mut self.state.handsfree);
                                let (prev_speaker, prev_muted) = self
                                    .state
                                    .active_call
                                    .as_ref()
                                    .map(|c| (c.phone_speaker, c.phone_muted))
                                    .unwrap_or((true, false));
                                self.state.active_call = Some(ActiveCall {
                                    from,
                                    from_name: from_name.clone(),
                                    call_id: event.call_id,
                                    phase: CallUiPhase::Connected,
                                    number: event.number.map(|s| s.into_string()).or_else(|| {
                                        self.state
                                            .active_call
                                            .as_ref()
                                            .and_then(|c| c.number.clone())
                                    }),
                                    contact_name: event
                                        .contact_name
                                        .map(|s| s.into_string())
                                        .or_else(|| {
                                            self.state
                                                .active_call
                                                .as_ref()
                                                .and_then(|c| c.contact_name.clone())
                                        }),
                                    answered_here: true,
                                    phone_speaker: prev_speaker,
                                    phone_muted: prev_muted,
                                    started_at: Instant::now(),
                                });
                                self.state.push_activity(
                                    ActivityCategory::Call,
                                    format!("Call connected on {from_name}"),
                                );
                            }
                            CallState::OffHook => {
                                // Answered on another device — stop ringing and clear banner;
                                // keep voice audio on the handset.
                                self.ringer.stop();
                                self.handsfree.on_offhook(false, &mut self.state.handsfree);
                                self.state.active_call = None;
                            }
                            CallState::Idle | CallState::Missed => {
                                self.ringer.stop();
                                self.handsfree.on_call_ended(&mut self.state.handsfree);
                                if let Some(c) = &mut self.state.active_call {
                                    if matches!(
                                        c.phase,
                                        CallUiPhase::Connected
                                            | CallUiPhase::Answering
                                            | CallUiPhase::Dialing
                                    ) {
                                        c.phase = CallUiPhase::Ended;
                                    } else {
                                        self.state.active_call = None;
                                    }
                                }
                                self.state.push_activity(
                                    ActivityCategory::Call,
                                    format!("Call ended on {from_name}"),
                                );
                            }
                            _ => {
                                self.ringer.stop();
                            }
                        }
                        self.refresh_tray();
                    }
                    EngineEvent::SmsEventReceived { from, event } => {
                        if self.state.sms_inbox.phone == Some(from) {
                            let name = event.contact_name.as_ref().map(|n| n.as_str().to_owned());
                            self.state
                                .sms_inbox
                                .apply_live_message(&event.message, name);
                        }
                        let from_name = self.peer_display_name(from);
                        let who = event
                            .contact_name
                            .as_ref()
                            .map(|s| s.as_str().to_owned())
                            .unwrap_or_else(|| event.message.address.as_str().to_owned());
                        let body = event.message.body.as_str().to_owned();
                        self.state.push_sms_history(SmsHistoryEntry {
                            device_name: from_name.clone(),
                            address: event.message.address.as_str().to_owned(),
                            contact_name: event
                                .contact_name
                                .as_ref()
                                .map(|s| s.as_str().to_owned()),
                            body: body.clone(),
                            outgoing: false,
                            when_unix_ms: if event.message.when_unix_ms > 0 {
                                event.message.when_unix_ms
                            } else {
                                now_unix_ms()
                            },
                        });
                        self.state.active_sms = Some(ActiveSms {
                            from,
                            from_name: from_name.clone(),
                            event,
                            reply_draft: String::new(),
                        });
                        if self.state.settings.mirror_notifications {
                            platform::post_os_notification(
                                &format!("Messages · {from_name}"),
                                &who,
                                &body,
                            );
                        }
                        self.state.push_activity(
                            ActivityCategory::Sms,
                            format!("Received SMS from {from_name}"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::NotifReceived { from, notif } => {
                        if !self.state.settings.mirror_notifications {
                            return;
                        }
                        self.state.upsert_notif(from, notif);
                        if let Some(n) = self.state.notifications.first() {
                            // Native banner: "{app_name} · {device}" title plus the source app's
                            // real icon, so the user always sees which app and which device.
                            let icon = self
                                .state
                                .notif_icons_scoped
                                .get(&(n.from_id, n.app_package.clone()))
                                .or_else(|| self.state.notif_icons_by_pkg.get(&n.app_package));
                            platform::post_app_notification(
                                &format!("{} · {}", n.app_name, n.from_name),
                                &n.title,
                                &n.body,
                                &notif_banner_id(n.from_id, &n.key),
                                &format!("{}:{}", hex_prefix(&n.from_id.0), n.app_package),
                                icon.map(Vec::as_slice),
                            );
                            // Non-PII activity log: app + device only, never title/body/OTP.
                            let summary =
                                format!("Notification from {} ({})", n.from_name, n.app_name);
                            self.state
                                .push_activity(ActivityCategory::Notification, summary);
                        }
                        self.refresh_tray();
                    }
                    EngineEvent::NotifRemovedReceived { from, key } => {
                        platform::withdraw_app_notification(&notif_banner_id(from, &key));
                        if self.state.remove_notif(Some(from), &key) {
                            self.refresh_tray();
                        }
                    }
                    EngineEvent::NotifIconReceived { from, icon } => {
                        self.state.cache_notif_icon(
                            from,
                            icon.app_package.into_string(),
                            icon.png_bytes.into_vec(),
                        );
                    }
                    EngineEvent::ScreenControlReceived { from, ctl } => {
                        let peer_name = self.peer_display_name(from);
                        match ctl.action {
                            ScreenAction::StartOffer => {
                                self.state.screen_status =
                                    format!("{peer_name} is sharing their screen.");
                                self.state.push_activity(
                                    ActivityCategory::Screen,
                                    format!("{peer_name} started screen sharing"),
                                );
                                if self.state.active_call.is_none()
                                    && (self.popup.is_none()
                                        || self.state.active_tab == PopupTab::Overview)
                                {
                                    self.open_popup(event_loop, PopupTab::ScreenSharing);
                                }
                                self.refresh_tray();
                            }
                            ScreenAction::Stop => {
                                if self
                                    .state
                                    .remote_screen
                                    .as_ref()
                                    .is_some_and(|r| r.from == from)
                                {
                                    self.state.remote_screen = None;
                                    self.state.screen_status =
                                        format!("{peer_name} stopped sharing.");
                                    self.refresh_tray();
                                } else if self.state.sharing_screen {
                                    self.state.screen_status =
                                        format!("{peer_name} stopped viewing.");
                                } else {
                                    self.state.screen_status =
                                        format!("{peer_name} stopped sharing.");
                                }
                            }
                            ScreenAction::RequestStart => {
                                self.state.pending_screen_request = Some((from, peer_name.clone()));
                                self.state.screen_status =
                                    format!("{peer_name} wants to view your screen.");
                                self.state.push_activity(
                                    ActivityCategory::Screen,
                                    format!("{peer_name} requested to view your screen"),
                                );
                                self.open_popup(event_loop, PopupTab::ScreenSharing);
                                self.refresh_tray();
                            }
                            _ => {}
                        }
                    }
                    EngineEvent::ScreenFrameReceived { from, frame } => {
                        if self.popup.is_none() {
                            return;
                        }
                        let from_name = self.peer_display_name(from);
                        let now = Instant::now();
                        let fps_est = match &self.state.remote_screen {
                            Some(prev) if prev.from == from => {
                                let dt = now.duration_since(prev.received_at).as_secs_f32();
                                if dt > 0.005 {
                                    let inst = (1.0 / dt).clamp(0.1, 60.0);
                                    if prev.fps_est > 0.0 {
                                        prev.fps_est * 0.7 + inst * 0.3
                                    } else {
                                        inst
                                    }
                                } else {
                                    prev.fps_est
                                }
                            }
                            _ => 0.0,
                        };
                        let was_none = self.state.remote_screen.is_none();
                        self.state.remote_screen = Some(RemoteScreenFrame {
                            from,
                            from_name,
                            seq: frame.seq,
                            width: frame.width,
                            height: frame.height,
                            format: frame.format,
                            bytes: frame.data.into_vec(),
                            received_at: now,
                            fps_est,
                        });
                        if was_none {
                            self.refresh_tray();
                        }
                    }
                    EngineEvent::FileIncoming {
                        from,
                        file_id,
                        name,
                        size,
                    } => {
                        let peer_name = self.peer_display_name(from);
                        self.state.upsert_transfer(
                            file_id,
                            from,
                            name.clone(),
                            0,
                            size,
                            true,
                            TransferStatus::Active,
                            None,
                        );
                        self.state.push_activity(
                            ActivityCategory::File,
                            format!("Receiving file from {peer_name}"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::FileProgress {
                        peer,
                        file_id,
                        name,
                        done,
                        total,
                        incoming,
                    } => {
                        self.state.upsert_transfer(
                            file_id,
                            peer,
                            name,
                            done,
                            total,
                            incoming,
                            TransferStatus::Active,
                            None,
                        );
                    }
                    EngineEvent::FileReceived {
                        from,
                        file_id,
                        name,
                        path,
                        size,
                    } => {
                        let peer_name = self.peer_display_name(from);
                        self.state.upsert_transfer(
                            file_id,
                            from,
                            name,
                            size,
                            size,
                            true,
                            TransferStatus::Done,
                            Some(path),
                        );
                        self.state.push_activity(
                            ActivityCategory::File,
                            format!("Received file from {peer_name}"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::FileFailed {
                        from,
                        file_id,
                        name,
                        reason,
                    } => {
                        let peer_name = self.peer_display_name(from);
                        self.state.upsert_transfer(
                            file_id,
                            from,
                            name,
                            0,
                            0,
                            true,
                            TransferStatus::Failed(reason),
                            None,
                        );
                        self.state.push_activity(
                            ActivityCategory::File,
                            format!("File transfer failed from {peer_name}"),
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::FileSent {
                        to,
                        file_id,
                        name,
                        ok,
                        reason,
                    } => {
                        let peer_name = self.peer_display_name(to);
                        let total = self
                            .state
                            .transfers
                            .iter()
                            .find(|t| t.file_id == file_id && t.peer == to && !t.incoming)
                            .map(|t| t.total)
                            .unwrap_or(0);
                        self.state.upsert_transfer(
                            file_id,
                            to,
                            name,
                            total,
                            total,
                            false,
                            if ok {
                                TransferStatus::Done
                            } else {
                                TransferStatus::Failed(reason.unwrap_or_else(|| "refused".into()))
                            },
                            None,
                        );
                        self.state.push_activity(
                            ActivityCategory::File,
                            if ok {
                                format!("Sent file to {peer_name}")
                            } else {
                                format!("File transfer to {peer_name} failed")
                            },
                        );
                        self.refresh_tray();
                    }
                    EngineEvent::CallCommandReceived { .. }
                    | EngineEvent::DialReceived { .. }
                    | EngineEvent::ContactsReqReceived { .. }
                    | EngineEvent::CallLogReqReceived { .. }
                    | EngineEvent::SmsSendReceived { .. }
                    | EngineEvent::SmsThreadsReqReceived { .. }
                    | EngineEvent::SmsMsgsReqReceived { .. }
                    | EngineEvent::NotifActionReceived { .. }
                    | EngineEvent::HotspotCmdReceived { .. } => {}
                    EngineEvent::ContactsRespReceived { from, resp } => {
                        if resp.offset == 0 {
                            self.state.contacts.clear();
                        }
                        let received = resp.contacts.len() as u32;
                        self.state.contacts.extend(resp.contacts.into_vec());
                        if resp.more && received > 0 && self.state.contacts.len() < 4000 {
                            self.engine.send(EngineCommand::RequestContacts {
                                to: from,
                                req: ContactsReq {
                                    offset: resp.offset.saturating_add(received),
                                    limit: 200,
                                },
                            });
                        } else {
                            self.state.dial_status = format!(
                                "Loaded {} contacts, {} recent calls.",
                                self.state.contacts.len(),
                                self.state.call_log.len()
                            );
                        }
                    }
                    EngineEvent::CallAudioStatusReceived { from, status } => {
                        let from_phone = self.state.connected_peers.get(&from).is_some_and(|p| {
                            p.platform == meshlink_proto::msg::Platform::AndroidPhone
                        });
                        if from_phone {
                            self.handsfree
                                .on_phone_audio(&status, &mut self.state.handsfree);
                        }
                    }
                    EngineEvent::FsListReqReceived { from, req } => {
                        let engine = self.engine.clone();
                        if !self.state.settings.share_files {
                            let resp = share::error_resp(req.request_id, share::OFF);
                            engine.send(EngineCommand::SendFsListResp { to: from, resp });
                            return;
                        }
                        if req.path.is_empty() && req.offset == 0 {
                            let who = self.peer_display_name(from);
                            self.state.push_activity(
                                ActivityCategory::File,
                                format!("{who} opened your shared files"),
                            );
                        }
                        let _ = std::thread::Builder::new()
                            .name("meshlink-share".into())
                            .spawn(move || {
                                let resp = share::list(&req);
                                engine.send(EngineCommand::SendFsListResp { to: from, resp });
                            });
                    }
                    EngineEvent::FsGetReceived { from, req } => {
                        let found = self
                            .state
                            .settings
                            .share_files
                            .then(|| share::resolve_file(req.path.as_str()))
                            .flatten();
                        match found {
                            Some(path) => self.engine.send(EngineCommand::SendFile {
                                to: Some(from),
                                path,
                            }),
                            None => self.engine.send(EngineCommand::SendFsListResp {
                                to: from,
                                resp: share::error_resp(req.request_id, "That file isn't shared."),
                            }),
                        }
                    }
                    EngineEvent::FsThumbReqReceived { from, req } => {
                        self.engine.send(EngineCommand::SendFsThumb {
                            to: from,
                            resp: FsThumbResp {
                                path: req.path,
                                png: Default::default(),
                            },
                        });
                    }
                    EngineEvent::FsListRespReceived { from, resp } => {
                        let b = &mut self.state.file_browser;
                        if b.device == Some(from) {
                            let error = resp.error.map(|e| e.into_string());
                            if resp.request_id == GET_ID_BIT | b.get_id {
                                b.status = error.unwrap_or_default();
                            } else if resp.request_id == b.request_id {
                                b.loading_since = None;
                                b.more = resp.more;
                                b.error = error;
                                b.entries.extend(resp.entries.into_vec());
                            }
                        }
                    }
                    EngineEvent::FsThumbRespReceived { from, resp } => {
                        let b = &mut self.state.file_browser;
                        let path = resp.path.into_string();
                        // Only previews this window asked for are kept.
                        if b.device == Some(from)
                            && b.thumbs_asked.contains(&path)
                            && !resp.png.is_empty()
                            && b.thumbs.len() < 500
                        {
                            b.thumbs.push((path, resp.png.to_vec()));
                        }
                    }
                    EngineEvent::SmsThreadsRespReceived { from, resp } => {
                        let inbox = &mut self.state.sms_inbox;
                        if inbox.phone == Some(from) {
                            for t in resp.threads.into_vec() {
                                if !inbox.threads.iter().any(|x| x.thread_id == t.thread_id) {
                                    inbox.threads.push(t);
                                }
                            }
                            inbox.threads_more = resp.more;
                            // Keep paging automatically so the whole inbox is browsable,
                            // capped to bound memory while the window is open.
                            if resp.more && inbox.threads.len() < 600 {
                                let offset = u32::try_from(inbox.threads.len()).unwrap_or(u32::MAX);
                                self.engine.send(EngineCommand::RequestSmsThreads {
                                    to: from,
                                    req: SmsThreadsReq { offset, limit: 50 },
                                });
                            } else {
                                inbox.loading_threads = false;
                            }
                        }
                    }
                    EngineEvent::SmsMsgsRespReceived { from, resp } => {
                        let inbox = &mut self.state.sms_inbox;
                        if inbox.phone == Some(from) && inbox.selected == Some(resp.thread_id) {
                            // The phone sends newest first; the conversation shows oldest first.
                            let mut page = resp.messages.into_vec();
                            page.reverse();
                            if inbox.loading_older {
                                page.retain(|m| !inbox.messages.iter().any(|x| x.id == m.id));
                                page.append(&mut inbox.messages);
                                inbox.messages = page;
                            } else {
                                inbox.messages = page;
                            }
                            inbox.messages_more = resp.more;
                            inbox.loading_messages = false;
                            inbox.loading_older = false;
                        }
                    }
                    EngineEvent::CallLogRespReceived { resp, .. } => {
                        self.state.call_log = resp.entries.into_vec();
                        self.state.dial_status = format!(
                            "Loaded {} contacts, {} recent calls.",
                            self.state.contacts.len(),
                            self.state.call_log.len()
                        );
                    }
                    EngineEvent::RingReceived { from, start } => {
                        if start {
                            let who = self.peer_display_name(from);
                            self.state.ringing_from = Some((from, who.clone()));
                            if self.state.settings.play_ring_sound {
                                self.ringer.start(Duration::from_secs(20));
                            }
                            self.state.push_activity(
                                ActivityCategory::Device,
                                format!("Find My Device ring from {who}"),
                            );
                            self.open_popup(event_loop, PopupTab::Overview);
                        } else {
                            self.ringer.stop();
                            self.state.ringing_from = None;
                        }
                    }
                    EngineEvent::HotspotInfoReceived { from, info } => {
                        let ip = std::net::Ipv4Addr::from(info.go_ipv4);
                        let ssid = info.ssid.as_str().to_owned();
                        let passphrase = info.passphrase.as_str().to_owned();
                        self.state.hotspot_status =
                            format!("Hotspot ready: {ssid} ({ip}:{})", info.port);
                        self.state.hotspot_creds = Some(HotspotCreds {
                            phone_id: from,
                            ssid,
                            passphrase,
                            go_ip: ip,
                            port: info.port,
                        });
                        self.state.push_activity(
                            ActivityCategory::Hotspot,
                            "Received phone hotspot credentials",
                        );
                    }
                }
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is_popup = self.popup.as_ref().map(|p| p.id() == id).unwrap_or(false);
        if !is_popup {
            return;
        }
        match event {
            WindowEvent::DroppedFile(path) => {
                if path.is_file() {
                    self.engine.send(EngineCommand::SendFile {
                        to: self.state.file_target,
                        path,
                    });
                    self.state
                        .push_activity(ActivityCategory::File, "Queued dropped file for transfer");
                }
                self.state.active_tab = PopupTab::FileTransfers;
                if let Some(p) = &self.popup {
                    p.request_redraw();
                }
            }
            WindowEvent::CloseRequested => {
                // Destroy popup + GL context, stop any remote screen stream, and release frame buffer.
                self.close_popup();
            }
            WindowEvent::RedrawRequested => {
                if let Some(popup) = &mut self.popup {
                    let actions = popup.render(&mut self.state);
                    for a in actions {
                        self.handle_ui_action(event_loop, a);
                    }
                }
            }
            other => {
                if let Some(popup) = &mut self.popup {
                    popup.handle_window_event(&other);
                }
            }
        }
    }
}

/// Marks `FS_GET` request ids so a refusal is never mistaken for a folder listing.
const GET_ID_BIT: u32 = 1 << 31;

/// Open a file/folder, or reveal a file in Finder / Explorer.
fn open_in_file_manager(path: &Path, reveal: bool) {
    if !path.exists() {
        let _ = std::fs::create_dir_all(if reveal {
            path.parent().unwrap_or(path)
        } else {
            path
        });
    }
    #[cfg(target_os = "macos")]
    let res = if reveal {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
    } else {
        std::process::Command::new("open").arg(path).spawn()
    };
    #[cfg(target_os = "windows")]
    let res = if reveal {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        std::process::Command::new("explorer").arg(arg).spawn()
    } else {
        std::process::Command::new("explorer").arg(path).spawn()
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let res: std::io::Result<std::process::Child> = Err(std::io::Error::other("unsupported"));
    match res {
        Ok(mut child) => {
            #[cfg(unix)]
            {
                let _ = std::thread::Builder::new()
                    .name("meshlink-reap".into())
                    .spawn(move || {
                        let _ = child.wait();
                    });
            }
            #[cfg(not(unix))]
            let _ = &mut child;
        }
        Err(e) => {
            eprintln!("[meshlink] cannot open {}: {e}", path.display());
        }
    }
}

fn main() {
    // libmalloc tuning (AGENTS.md §1) comes from the launcher's environment: `LSEnvironment` in
    // Info.plist and the LaunchAgent's `EnvironmentVariables`. Never re-exec here — see
    // `platform/macos/memory.rs` for why that hides the menu-bar icon.
    let open_qr_on_start = std::env::args().any(|a| a == "--pair");
    // Login autostart passes `--background` so it starts silently in the menu bar; manual launches
    // from Finder, Applications, or Spotlight open the Hub window immediately.
    let open_hub_on_start = !open_qr_on_start && !std::env::args().any(|a| a == "--background");

    // One agent per user: a second launch (Finder, login item, launchd) exits quietly.
    let Some(instance_lock) = autostart::acquire_single_instance() else {
        autostart::signal_running_instance();
        eprintln!("[meshlink] another MeshLink agent is already running");
        return;
    };

    let settings = AppSettings::load();
    if let Err(e) = autostart::sync_on_startup(settings.start_at_login) {
        eprintln!("[meshlink] run-at-login sync warning: {e}");
    }

    let store: Arc<dyn SecretStore> = Arc::from(secret_store());

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("failed to build winit event loop");
    let proxy = event_loop.create_proxy();

    // Read the identity OFF the main thread. On macOS this read can sit inside a Keychain
    // authorization prompt for as long as the user leaves it unanswered (every ad-hoc re-signed
    // build triggers a new one). Doing it before the event loop meant no menu-bar icon at all.
    spawn_secret_loader(Arc::clone(&store), proxy.clone());

    let open_tab = if open_hub_on_start {
        Some(PopupTab::Overview)
    } else {
        None
    };
    let mut shell = Shell {
        phase: Phase::Booting(Box::new(Boot {
            settings,
            store,
            proxy,
            tray: None,
            reopen_guard: None,
            wake_guard: None,
            open_qr_on_start,
            open_tab,
            loading: true,
            failure: None,
            restart_requested: false,
        })),
    };

    let _ = event_loop.run_app(&mut shell);

    let should_restart = shell.restart_requested();
    drop(shell);
    // Release single-instance lock BEFORE spawning the restarted instance so it acquires it cleanly.
    drop(instance_lock);
    if should_restart {
        if let Err(e) = autostart::spawn_new_instance() {
            eprintln!("[meshlink] restart failed: {e}");
        }
    }
}

/// Read the identity keypair (created on first run) and the paired-peer table from secure storage
/// on a dedicated thread, then hand them to the main thread.
fn spawn_secret_loader(store: Arc<dyn SecretStore>, proxy: EventLoopProxy<UserEvent>) {
    let spawned = std::thread::Builder::new()
        .name("meshlink-keychain".into())
        .spawn(move || {
            let result = load_or_create_identity(store.as_ref())
                .map(|identity| {
                    let peers = store
                        .load_secret(PEERS_SECRET_NAME)
                        .ok()
                        .flatten()
                        .and_then(|b| PeerTable::from_bytes(&b).ok())
                        .unwrap_or_default();
                    LoadedSecrets { identity, peers }
                })
                .map_err(|e| e.to_string());
            if let Err(e) = &result {
                eprintln!("[meshlink] identity load failed: {e}");
            }
            let _ = proxy.send_event(UserEvent::SecretsLoaded(result));
        });
    if let Err(e) = spawned {
        eprintln!("[meshlink] cannot spawn keychain thread: {e}");
    }
}

/// Startup phase: the menu-bar icon is live while secure storage is being read.
struct Boot {
    settings: AppSettings,
    store: Arc<dyn SecretStore>,
    proxy: EventLoopProxy<UserEvent>,
    tray: Option<TrayController>,
    reopen_guard: Option<crate::platform::ReopenGuard>,
    wake_guard: Option<crate::platform::WakeGuard>,
    open_qr_on_start: bool,
    /// Hub tab to open as soon as startup finishes (launch from Finder, or a click while starting).
    open_tab: Option<PopupTab>,
    loading: bool,
    failure: Option<String>,
    restart_requested: bool,
}

impl Boot {
    fn snapshot(&self) -> MenuSnapshot {
        let store_name = if cfg!(target_os = "macos") {
            "macOS Keychain"
        } else {
            "secure storage"
        };
        let line = match &self.failure {
            Some(_) => format!("Couldn't unlock MeshLink's key in {store_name}"),
            None => format!("Starting — waiting for {store_name} access…"),
        };
        MenuSnapshot::starting(line, self.failure.is_some(), self.settings.show_in_dock)
    }

    fn refresh_tray(&self) {
        if let Some(t) = &self.tray {
            t.refresh_snapshot(self.snapshot());
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        platform::set_show_in_dock(self.settings.show_in_dock);
        if self.tray.is_none() {
            let tray_proxy = self.proxy.clone();
            let on_action: Arc<dyn Fn(TrayAction) + Send + Sync> = Arc::new(move |action| {
                let _ = tray_proxy.send_event(UserEvent::Tray(action));
            });
            let visible = self.settings.show_menubar_icon;
            match TrayController::new(self.snapshot(), visible, on_action) {
                Ok(t) => self.tray = Some(t),
                Err(e) => eprintln!("[meshlink] tray/menubar init warning: {e}"),
            }
        }
        if self.reopen_guard.is_none() {
            let reopen_proxy = self.proxy.clone();
            self.reopen_guard = Some(platform::install_reopen_handler(Box::new(move || {
                let _ = reopen_proxy.send_event(UserEvent::Tray(TrayAction::OpenHub));
            })));
        }
        if self.wake_guard.is_none() {
            let wake_proxy = self.proxy.clone();
            self.wake_guard = Some(platform::install_wake_observer(Box::new(move || {
                let _ = wake_proxy.send_event(UserEvent::SystemWoke);
            })));
        }
    }

    fn handle_tray(&mut self, event_loop: &ActiveEventLoop, action: TrayAction) {
        let tab = match action {
            TrayAction::OpenHub => Some(PopupTab::Overview),
            TrayAction::OpenDevices => Some(PopupTab::Devices),
            TrayAction::OpenNotifications => Some(PopupTab::Notifications),
            TrayAction::OpenMessages => Some(PopupTab::Messages),
            TrayAction::OpenCallSms => Some(PopupTab::CallsMessages),
            TrayAction::OpenScreen => Some(PopupTab::ScreenSharing),
            TrayAction::OpenFiles => Some(PopupTab::FileTransfers),
            TrayAction::OpenSettings => Some(PopupTab::Settings),
            TrayAction::ShowQrPairing => {
                self.open_qr_on_start = true;
                None
            }
            TrayAction::RetryStartup => {
                if !self.loading {
                    self.loading = true;
                    self.failure = None;
                    spawn_secret_loader(Arc::clone(&self.store), self.proxy.clone());
                    self.refresh_tray();
                }
                None
            }
            TrayAction::ToggleDockIcon => {
                self.settings.show_in_dock = !self.settings.show_in_dock;
                if !self.settings.show_in_dock {
                    self.settings.show_menubar_icon = true;
                    if let Some(t) = &self.tray {
                        t.set_visible(true);
                    }
                }
                platform::set_show_in_dock(self.settings.show_in_dock);
                if let Err(e) = self.settings.save() {
                    eprintln!("[meshlink] settings save failed: {e}");
                }
                self.refresh_tray();
                None
            }
            TrayAction::Restart => {
                self.restart_requested = true;
                event_loop.exit();
                None
            }
            TrayAction::Quit => {
                event_loop.exit();
                None
            }
            TrayAction::TogglePause | TrayAction::RingPeer(_) | TrayAction::DisconnectPeer(_) => {
                None
            }
        };
        if tab.is_some() {
            // Opened automatically once the key is unlocked; the menu explains the wait.
            self.open_tab = tab;
        }
    }
}

enum Phase {
    Booting(Box<Boot>),
    Running(Box<DesktopApp>),
    /// Transient while moving from `Booting` to `Running`.
    Launching,
}

/// Top-level winit handler: a booting shell that becomes the full app once secrets are loaded.
struct Shell {
    phase: Phase,
}

impl Shell {
    fn restart_requested(&self) -> bool {
        match &self.phase {
            Phase::Booting(b) => b.restart_requested,
            Phase::Running(app) => app.restart_requested,
            Phase::Launching => false,
        }
    }

    fn launch(&mut self, event_loop: &ActiveEventLoop, secrets: LoadedSecrets) {
        let Phase::Booting(boot) = std::mem::replace(&mut self.phase, Phase::Launching) else {
            return;
        };
        let open_tab = boot.open_tab;
        let mut app = DesktopApp::launch(*boot, secrets);
        // Installs anything not carried over and applies `open_qr_on_start`.
        app.resumed(event_loop);
        app.refresh_tray();
        if let Some(tab) = open_tab {
            if !app.open_qr_on_start {
                app.open_popup(event_loop, tab);
            }
        }
        self.phase = Phase::Running(Box::new(app));
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        match &mut self.phase {
            Phase::Booting(boot) => boot.resumed(event_loop),
            Phase::Running(app) => app.resumed(event_loop),
            Phase::Launching => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if let Phase::Running(app) = &mut self.phase {
            app.user_event(event_loop, event);
            return;
        }
        match event {
            UserEvent::SecretsLoaded(Ok(secrets)) => self.launch(event_loop, secrets),
            UserEvent::SecretsLoaded(Err(e)) => {
                if let Phase::Booting(boot) = &mut self.phase {
                    boot.loading = false;
                    boot.failure = Some(e);
                    boot.refresh_tray();
                    platform::post_os_notification(
                        "MeshLink can't start yet",
                        "Keychain access was denied or failed",
                        "Click the MeshLink menu-bar icon and choose Retry, then allow access.",
                    );
                }
            }
            UserEvent::Tray(action) => {
                if let Phase::Booting(boot) = &mut self.phase {
                    boot.handle_tray(event_loop, action);
                }
            }
            _ => {}
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Phase::Running(app) = &mut self.phase {
            app.window_event(event_loop, id, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Phase::Running(app) = &mut self.phase {
            app.about_to_wait(event_loop);
        }
    }
}

impl DesktopApp {
    /// Build the engine, runtime thread, and full app state once secrets are available.
    fn launch(boot: Boot, secrets: LoadedSecrets) -> Self {
        let Boot {
            settings,
            store,
            proxy,
            tray,
            reopen_guard,
            wake_guard,
            open_qr_on_start,
            ..
        } = boot;
        let LoadedSecrets { identity, peers } = secrets;

        let name = device_hostname();
        let local_id = identity.device_id();
        let mut cfg = EngineConfig::desktop(identity, name.clone(), local_platform());
        cfg.peers = peers.clone();

        let (engine, handle, engine_events) = MeshEngine::new(cfg);
        handle.set_download_dir(crate::state::default_download_dir());
        if settings.connections_paused {
            handle.send(EngineCommand::SetPaused(true));
        }

        // Start the native clipboard listener; changes are handled on the main thread.
        let clipboard: Arc<dyn ClipboardBackend> = Arc::from(clipboard_backend());
        let clip_proxy = proxy.clone();
        if let Err(e) = clipboard.start_listener(Box::new(move |content| {
            let _ = clip_proxy.send_event(UserEvent::LocalClip(content));
        })) {
            eprintln!("[meshlink] clipboard listener warning: {e}");
        }

        let (tokio_tx, tokio_rx) = tokio::sync::mpsc::unbounded_channel::<BgTask>();
        spawn_runtime(engine, engine_events, proxy.clone(), tokio_rx);

        // Native notifications (permission is requested here, after the Keychain step, so the
        // two macOS prompts never stack). Clicking a banner opens the Notifications screen.
        let click_proxy = proxy.clone();
        let notify_guard = platform::init_notifications(Box::new(move || {
            let _ = click_proxy.send_event(UserEvent::Tray(TrayAction::OpenNotifications));
        }));

        let hf_proxy = proxy.clone();
        let handsfree = crate::handsfree::HandsFreeBridge::new(Box::new(move |ev| {
            let _ = hf_proxy.send_event(UserEvent::HandsFree(ev));
        }));

        DesktopApp {
            state: {
                let mut st = AppState::new(
                    local_id,
                    name,
                    meshlink_engine::session::DEFAULT_PORT,
                    settings,
                    &peers,
                );
                st.board = board::WidgetBoard::load();
                ui::motion::set_style(st.board.motion);
                st
            },
            engine: handle,
            clipboard,
            store,
            tray,
            popup: None,
            ringer: DesktopRinger::new(),
            handsfree,
            screen_sharer: ScreenSharer::new(),
            proxy,
            tokio_tx,
            _discovery: None,
            _reopen_guard: reopen_guard,
            _wake_guard: wake_guard,
            _notify_guard: notify_guard,
            open_qr_on_start,
            open_hub_on_start: false,
            restart_requested: false,
            local_clip_seq: 0,
        }
    }
}

/// Stable per-notification banner id (hash, so the raw Android notification key never leaves
/// the process as an identifier).
fn notif_banner_id(from: meshlink_proto::DeviceId, key: &str) -> String {
    let mut buf = Vec::with_capacity(16 + key.len());
    buf.extend_from_slice(&from.0);
    buf.extend_from_slice(key.as_bytes());
    format!("notif-{}", hex_prefix(&sha256(&buf)))
}

fn hex_prefix(bytes: &[u8]) -> String {
    bytes.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Single worker thread with a tokio `current_thread` runtime hosting the engine (AGENTS.md §2).
fn spawn_runtime(
    engine: MeshEngine,
    mut engine_events: tokio::sync::mpsc::UnboundedReceiver<EngineEvent>,
    ev_proxy: EventLoopProxy<UserEvent>,
    mut tokio_rx: tokio::sync::mpsc::UnboundedReceiver<BgTask>,
) {
    // Single worker thread with tokio `current_thread` runtime (AGENTS.md §2).
    std::thread::Builder::new()
        .name("meshlink-tokio".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio current_thread runtime");
            rt.block_on(async move {
                // One-shot ~1s post-startup diagnostic check for the native menu bar item.
                let diag_proxy = ev_proxy.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let _ = diag_proxy.send_event(UserEvent::DiagnoseMenuBar);
                });

                let engine_task = tokio::spawn(async move {
                    if let Err(e) = engine.run().await {
                        eprintln!("[meshlink] engine error: {e}");
                    }
                });
                let forward_proxy = ev_proxy.clone();
                let forward_task = tokio::spawn(async move {
                    while let Some(ev) = engine_events.recv().await {
                        if forward_proxy.send_event(UserEvent::Engine(ev)).is_err() {
                            break;
                        }
                    }
                });
                #[cfg(unix)]
                if let Some(listener) = autostart::bind_reopen_listener() {
                    let reopen_proxy = ev_proxy.clone();
                    tokio::spawn(async move {
                        while listener.accept().await.is_ok() {
                            let open = UserEvent::Tray(TrayAction::OpenHub);
                            if reopen_proxy.send_event(open).is_err() {
                                break;
                            }
                        }
                    });
                }
                let ble_proxy = ev_proxy;
                let bg_task = tokio::spawn(async move {
                    while let Some(task) = tokio_rx.recv().await {
                        match task {
                            BgTask::BleHotspotWake {
                                local_id,
                                phone_id,
                                pair_key,
                                engine,
                            } => {
                                let p = ble_proxy.clone();
                                tokio::spawn(async move {
                                    let status = |r: Result<String, String>| {
                                        let _ = p.send_event(UserEvent::HotspotResult(r));
                                    };
                                    let info = match ble::send_hotspot_wake(
                                        local_id,
                                        pair_key,
                                        WakeOp::StartP2pGroup,
                                    )
                                    .await
                                    {
                                        Ok(info) => info,
                                        Err(e) => {
                                            status(Err(e));
                                            return;
                                        }
                                    };
                                    let ssid = info.ssid.as_str().to_owned();
                                    let pass = info.passphrase.as_str().to_owned();
                                    let ip = std::net::Ipv4Addr::from(info.go_ipv4);
                                    let _ = p.send_event(UserEvent::HotspotCreds(HotspotCreds {
                                        phone_id,
                                        ssid: ssid.clone(),
                                        passphrase: pass.clone(),
                                        go_ip: ip,
                                        port: info.port,
                                    }));
                                    let creds = format!("{ssid} / password {pass} ({ip})");
                                    status(Ok(format!("Phone hotspot up: {creds}. Joining…")));
                                    match ble::join_hotspot(&ssid, &pass).await {
                                        Ok(()) => status(Ok(format!(
                                            "Joined {ssid}. Connecting to phone at {ip}…"
                                        ))),
                                        Err(e) => {
                                            status(Err(format!("{e}. Join manually: {creds}")))
                                        }
                                    }
                                    let addr = std::net::SocketAddr::new(ip.into(), info.port);
                                    for _ in 0..20 {
                                        engine.send(EngineCommand::PeerDiscovered {
                                            device_id: phone_id,
                                            addr,
                                        });
                                        tokio::time::sleep(Duration::from_secs(3)).await;
                                    }
                                });
                            }
                            BgTask::JoinHotspot { creds, engine } => {
                                let p = ble_proxy.clone();
                                tokio::spawn(async move {
                                    let status = |r: Result<String, String>| {
                                        let _ = p.send_event(UserEvent::HotspotResult(r));
                                    };
                                    match ble::join_hotspot(&creds.ssid, &creds.passphrase).await {
                                        Ok(()) => status(Ok(format!(
                                            "Joined {} — connecting to {}:{}…",
                                            creds.ssid, creds.go_ip, creds.port
                                        ))),
                                        Err(e) => status(Err(format!(
                                            "{e}. Join manually: {} / password {}",
                                            creds.ssid, creds.passphrase
                                        ))),
                                    }
                                    let addr =
                                        std::net::SocketAddr::new(creds.go_ip.into(), creds.port);
                                    for _ in 0..20 {
                                        engine.send(EngineCommand::PeerDiscovered {
                                            device_id: creds.phone_id,
                                            addr,
                                        });
                                        tokio::time::sleep(Duration::from_secs(3)).await;
                                    }
                                });
                            }
                        }
                    }
                });
                let _ = tokio::join!(engine_task, forward_task, bg_task);
            });
        })
        .expect("spawn tokio thread");
}
