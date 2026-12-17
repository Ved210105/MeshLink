//! One deterministic sample of every v1 message type (shared by golden + roundtrip tests).
#![allow(dead_code)]

use meshlink_proto::msg::*;
use meshlink_proto::{BBytes, BStr, BVec, ClipId, DeviceId, Message};

fn t<const N: usize>(s: &str) -> BStr<N> {
    BStr::new(s).unwrap()
}

pub fn all() -> Vec<(&'static str, Message)> {
    let dev = DeviceId([0x11; 16]);
    let meta = ClipMeta {
        clip_id: ClipId(0x0123_4567_89ab_cdef_0011_2233_4455_6677),
        origin: dev,
        lamport: 42,
    };
    let sms = SmsMessage {
        id: 9001,
        thread_id: 77,
        address: t("+15550100"),
        body: t("Running 5 min late"),
        when_unix_ms: 1_790_000_000_000,
        outgoing: false,
        read: false,
    };
    vec![
        (
            "hello",
            Message::Hello(DeviceHello {
                proto_version: 1,
                device_id: dev,
                name: t("Ved's MacBook"),
                platform: Platform::MacOs,
                caps: Caps(Caps::CLIP_TEXT | Caps::CLIP_IMAGE | Caps::WEBP | Caps::ZSTD),
                battery: Some(Battery {
                    percent: 87,
                    charging: true,
                }),
                app_version: t("0.1.0"),
            }),
        ),
        ("ping", Message::Ping(Ping { nonce: 0xdead_beef })),
        ("pong", Message::Pong(Pong { nonce: 0xdead_beef })),
        (
            "ack",
            Message::Ack(Ack {
                stream: 3,
                seq: 99,
                credit: 1 << 20,
            }),
        ),
        (
            "error",
            Message::Error(ErrorMsg {
                code: ErrorCode::UnknownType,
                ref_seq: Some(5),
                ref_id: None,
                message: Some(t("type 0x99")),
            }),
        ),
        ("rekey", Message::Rekey(Rekey)),
        (
            "peer_roster",
            Message::PeerRoster(PeerRoster {
                my_listen_port: 47820,
                peers: BVec::new(vec![PeerRosterEntry {
                    device_id: dev,
                    public_key: [0x22; 32],
                    name: t("Ved's Phone"),
                    platform: Platform::AndroidPhone,
                    pair_key: [0x33; 32],
                    last_addr: Some(t("192.168.0.102:47820")),
                }])
                .unwrap(),
            }),
        ),
        (
            "clip_offer",
            Message::ClipOffer(ClipOffer {
                meta,
                kind: ClipKind::Image,
                mime: t("image/png"),
                size: 12_000_000,
                sha256: [0xab; 32],
                thumbnail: Some(BBytes::new(vec![0x52, 0x49, 0x46, 0x46]).unwrap()),
                preview: None,
            }),
        ),
        (
            "clip_data",
            Message::ClipData(Blob(vec![0x89, b'P', b'N', b'G'])),
        ),
        (
            "clip_pull",
            Message::ClipPull(ClipPull {
                clip_id: meta.clip_id,
            }),
        ),
        (
            "history_req",
            Message::HistoryReq(HistoryReq { max_items: 25 }),
        ),
        (
            "history_resp",
            Message::HistoryResp(HistoryResp {
                items: BVec::new(vec![ClipOffer {
                    meta,
                    kind: ClipKind::Text,
                    mime: t("text/plain;charset=utf-8"),
                    size: 11,
                    sha256: [0xcd; 32],
                    thumbnail: None,
                    preview: Some(t("hello world")),
                }])
                .unwrap(),
            }),
        ),
        (
            "clip_text",
            Message::ClipboardText(ClipboardText {
                meta,
                text: t("hello, mesh ✓"),
            }),
        ),
        (
            "clip_image",
            Message::ClipboardImage(ClipboardImage {
                meta,
                format: ImageFormat::WebpLossless,
                original_format: ImageFormat::Png,
                width: 3840,
                height: 2160,
                size: 4_321_000,
                sha256: [0x01; 32],
                original_sha256: [0x02; 32],
            }),
        ),
        (
            "notif_post",
            Message::NotifPost(NotifPost {
                key: t("0|com.google.android.apps.messaging|1|null|10123"),
                app_package: t("com.google.android.apps.messaging"),
                app_name: t("Messages"),
                title: t("Alex"),
                text: t("Lunch?"),
                when_unix_ms: 1_790_000_000_000,
                actions: BVec::new(vec![NotifActionDesc {
                    title: t("Reply"),
                    is_reply: true,
                }])
                .unwrap(),
                icon_sha256: None,
            }),
        ),
        (
            "notif_removed",
            Message::NotifRemoved(NotifRemoved { key: t("k1") }),
        ),
        (
            "notif_action",
            Message::NotifAction(NotifAction {
                key: t("k1"),
                action_index: 0,
                reply: Some(t("Sure!")),
            }),
        ),
        (
            "notif_icon",
            Message::NotifIcon(NotifIcon {
                app_package: t("com.google.android.apps.messaging"),
                sha256: [0x42; 32],
                png_bytes: BBytes::new(vec![0x89, b'P', b'N', b'G']).unwrap(),
            }),
        ),
        (
            "call_state",
            Message::CallEvent(CallEvent {
                call_id: 7,
                state: CallState::Ringing,
                number: Some(t("+15550100")),
                contact_name: Some(t("Alex")),
                photo_sha256: None,
                sim_slot: 0,
                when_unix_ms: 1_790_000_000_000,
            }),
        ),
        (
            "call_cmd",
            Message::CallCommand(CallCommand {
                call_id: 7,
                action: CallAction::DeclineWithSms,
                sms_text: Some(t("Can't talk now")),
            }),
        ),
        (
            "calllog_req",
            Message::CallLogReq(CallLogReq {
                before_unix_ms: None,
                limit: 50,
            }),
        ),
        (
            "calllog_resp",
            Message::CallLogResp(CallLogResp {
                entries: BVec::new(vec![CallLogEntry {
                    number: t("+15550100"),
                    contact_name: None,
                    kind: CallLogKind::Missed,
                    when_unix_ms: 1_790_000_000_000,
                    duration_s: 0,
                }])
                .unwrap(),
                more: false,
            }),
        ),
        (
            "call_dial",
            Message::DialCommand(DialCommand {
                number: t("+15550100"),
                sim_slot: None,
            }),
        ),
        (
            "call_audio",
            Message::CallAudioStatus(CallAudioStatus {
                bluetooth_on: true,
                hfp_connected: BVec::new(vec![t("FC:B2:14:96:AC:17")]).unwrap(),
                sco_device: Some(t("FC:B2:14:96:AC:17")),
                route: AudioRoute::Bluetooth,
                in_call: true,
            }),
        ),
        (
            "contacts_req",
            Message::ContactsReq(ContactsReq {
                offset: 0,
                limit: 200,
            }),
        ),
        (
            "contacts_resp",
            Message::ContactsResp(ContactsResp {
                offset: 0,
                contacts: BVec::new(vec![ContactEntry {
                    name: t("Alex"),
                    number: t("+15550100"),
                    label: Some(t("Mobile")),
                }])
                .unwrap(),
                more: false,
            }),
        ),
        (
            "sms_threads_req",
            Message::SmsThreadsReq(SmsThreadsReq {
                offset: 0,
                limit: 50,
            }),
        ),
        (
            "sms_threads_resp",
            Message::SmsThreadsResp(SmsThreadsResp {
                threads: BVec::new(vec![SmsThread {
                    thread_id: 77,
                    addresses: BVec::new(vec![t("+15550100")]).unwrap(),
                    contact_name: Some(t("Alex")),
                    snippet: t("Running 5 min late"),
                    last_unix_ms: 1_790_000_000_000,
                    unread: 1,
                }])
                .unwrap(),
                more: true,
            }),
        ),
        (
            "sms_msgs_req",
            Message::SmsMsgsReq(SmsMsgsReq {
                thread_id: 77,
                before_unix_ms: Some(1),
                limit: 100,
            }),
        ),
        (
            "sms_msgs_resp",
            Message::SmsMsgsResp(SmsMsgsResp {
                thread_id: 77,
                messages: BVec::new(vec![sms.clone()]).unwrap(),
                more: false,
            }),
        ),
        (
            "sms_send",
            Message::SmsSendCommand(SmsSendCommand {
                request_id: 1,
                thread_id: Some(77),
                address: t("+15550100"),
                body: t("On my way"),
                sim_slot: None,
            }),
        ),
        (
            "sms_event",
            Message::SmsEvent(SmsEvent {
                message: sms,
                contact_name: Some(t("Alex")),
            }),
        ),
        (
            "hotspot_cmd",
            Message::HotspotWakeCommand(HotspotWakeCommand {
                action: HotspotAction::Start,
                mode: HotspotMode::P2pGroup,
            }),
        ),
        (
            "hotspot_info",
            Message::HotspotInfo(HotspotInfo {
                ssid: t("DIRECT-ml-7Kq2"),
                passphrase: t("correct-horse-battery"),
                band: WifiBand::Ghz5,
                mode: HotspotMode::P2pGroup,
                go_ipv4: [192, 168, 49, 1],
                port: 47820,
                expires_unix: 1_790_000_600,
            }),
        ),
        (
            "file_offer",
            Message::FileOffer(FileOffer {
                file_id: 5,
                stream: 9,
                name: t("report.pdf"),
                size: 1_048_576,
                sha256: [0x0f; 32],
                mime: Some(t("application/pdf")),
            }),
        ),
        (
            "file_accept",
            Message::FileAccept(FileAccept {
                file_id: 5,
                resume_offset: 65_503,
            }),
        ),
        ("file_data", Message::FileChunk(Blob(vec![1, 2, 3, 4, 5]))),
        (
            "fs_list_req",
            Message::FsListReq(FsListReq {
                request_id: 7,
                path: t("photos"),
                offset: 100,
                limit: 100,
            }),
        ),
        (
            "fs_list_resp",
            Message::FsListResp(FsListResp {
                request_id: 7,
                entries: BVec::new(vec![FsEntry {
                    path: t("media:42"),
                    name: t("IMG_0042.jpg"),
                    is_dir: false,
                    size: 2_097_152,
                    modified_unix_ms: 1_790_000_000_000,
                    has_thumb: true,
                }])
                .unwrap(),
                more: true,
                error: None,
            }),
        ),
        (
            "fs_get",
            Message::FsGet(FsGet {
                request_id: 8,
                path: t("media:42"),
            }),
        ),
        (
            "fs_thumb_req",
            Message::FsThumbReq(FsThumbReq {
                path: t("media:42"),
            }),
        ),
        (
            "fs_thumb_resp",
            Message::FsThumbResp(FsThumbResp {
                path: t("media:42"),
                png: BBytes::new(vec![0x89, 0x50, 0x4e, 0x47]).unwrap(),
            }),
        ),
        (
            "file_done",
            Message::FileDone(FileDone {
                file_id: 5,
                ok: true,
                reason: None,
            }),
        ),
        (
            "screen_ctl",
            Message::ScreenControl(ScreenControl {
                action: ScreenAction::StartOffer,
                width: 1280,
                height: 720,
                fps: 8,
            }),
        ),
        (
            "screen_frame",
            Message::ScreenFrame(ScreenFrame {
                seq: 1,
                width: 1280,
                height: 720,
                format: ImageFormat::Jpeg,
                data: BBytes::new(vec![0xFF, 0xD8, 0xFF, 0xD9]).unwrap(),
            }),
        ),
        ("ring", Message::Ring(Ring { start: true })),
        (
            "action",
            Message::Action(Action {
                kind: ActionKind::OpenUrl,
                arg: Some(t("https://example.com")),
            }),
        ),
        (
            "status",
            Message::Status(Status {
                battery: Some(Battery {
                    percent: 50,
                    charging: false,
                }),
                network: NetworkKind::Wifi,
                signal: Some(3),
            }),
        ),
    ]
}
