//! Message catalogue v1 (ARCHITECTURE_PLAN.md §2.4, refined in `docs/protocol.md`).
//!
//! Type codes are **append-only**. A message is either `postcard`-encoded (`pc`) or a raw blob
//! chunk (`raw`). Optional types set [`Flags::OPTIONAL`](crate::Flags::OPTIONAL) on the wire.

pub mod call;
pub mod clip;
pub mod ctl;
pub mod device;
pub mod file;
pub mod hotspot;
pub mod notif;
pub mod screen;
pub mod sms;

pub use call::*;
pub use clip::*;
pub use ctl::*;
pub use device::*;
pub use file::*;
pub use hotspot::*;
pub use notif::*;
pub use screen::*;
pub use sms::*;

use crate::{Flags, ProtoError};

/// Generic string field (≤ 4 KiB).
pub type Text = crate::BStr<{ crate::limits::MAX_STRING }>;
/// Short string field (names, numbers, mime types).
pub type ShortText = crate::BStr<128>;

/// Raw blob chunk payload (`CLIP_DATA` / `FILE_DATA`): no postcard wrapper on the wire.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Blob(pub Vec<u8>);

impl core::fmt::Debug for Blob {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

/// Scheduling class: control/call/text frames always preempt blob chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Control, calls, SMS, text clips, offers/headers.
    High,
    /// Blob chunks.
    Bulk,
}

fn decode_pc<'a, T: serde::Deserialize<'a>>(payload: &'a [u8]) -> Result<T, ProtoError> {
    // Trailing bytes are tolerated: they are extension fields from a newer peer (§3.4).
    let (v, _rest) = postcard::take_from_bytes::<T>(payload)?;
    Ok(v)
}

macro_rules! define_messages {
    ( $( $code:literal => $variant:ident($ty:ty), $const:ident, $kind:ident, $opt:literal; )* ) => {
        /// Wire type codes.
        pub mod types {
            $( pub const $const: u8 = $code; )*
        }

        /// Every v1 message.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Message {
            $( $variant($ty), )*
        }

        impl Message {
            /// Wire type code of this message.
            pub fn msg_type(&self) -> u8 {
                match self { $( Message::$variant(_) => $code, )* }
            }

            /// `true` if this build knows the type code.
            pub fn is_known_type(ty: u8) -> bool {
                matches!(ty, $( $code )|*)
            }

            /// `true` if the type is a raw blob chunk (no postcard, no reassembly).
            pub fn is_blob_type(ty: u8) -> bool {
                match ty { $( $code => define_messages!(@blob $kind), )* _ => false }
            }

            /// `true` if the type is marked OPTIONAL in the catalogue.
            pub fn is_optional_type(ty: u8) -> bool {
                match ty { $( $code => $opt, )* _ => false }
            }

            /// Default flags to put on the first frame of this message.
            pub fn default_flags(&self) -> Flags {
                if Self::is_optional_type(self.msg_type()) { Flags::OPTIONAL } else { Flags::empty() }
            }

            /// Encode the (uncompressed, unchunked) payload.
            pub fn encode_payload(&self) -> Result<Vec<u8>, ProtoError> {
                match self { $( Message::$variant(m) => define_messages!(@enc $kind, m), )* }
            }

            /// Decode a complete (reassembled, decompressed) payload of type `ty`.
            ///
            /// `flags` are the flags of the frame(s) carrying it, used to classify unknown types.
            pub fn decode_payload(ty: u8, flags: Flags, payload: &[u8]) -> Result<Message, ProtoError> {
                match ty {
                    $( $code => Ok(Message::$variant(define_messages!(@dec $kind, $ty, payload)?)), )*
                    other => Err(ProtoError::UnknownType { ty: other, optional: flags.contains(Flags::OPTIONAL) }),
                }
            }
        }
    };
    (@blob raw) => { true };
    (@blob pc) => { false };
    (@enc raw, $m:ident) => { Ok($m.0.clone()) };
    (@enc pc, $m:ident) => { postcard::to_allocvec($m).map_err(ProtoError::from) };
    (@dec raw, $ty:ty, $p:ident) => { Ok::<$ty, ProtoError>(Blob($p.to_vec())) };
    (@dec pc, $ty:ty, $p:ident) => { decode_pc::<$ty>($p) };
}

define_messages! {
    // --- control ---------------------------------------------------------------------------
    0x01 => Hello(DeviceHello), HELLO, pc, false;
    0x02 => Ping(Ping), PING, pc, false;
    0x03 => Pong(Pong), PONG, pc, false;
    0x04 => Ack(Ack), ACK, pc, false;
    0x05 => Error(ErrorMsg), ERROR, pc, false;
    0x06 => Rekey(Rekey), REKEY, pc, false;
    0x07 => PeerRoster(PeerRoster), PEER_ROSTER, pc, true;
    // --- clipboard -------------------------------------------------------------------------
    0x10 => ClipOffer(ClipOffer), CLIP_OFFER, pc, false;
    0x11 => ClipData(Blob), CLIP_DATA, raw, false;
    0x12 => ClipPull(ClipPull), CLIP_PULL, pc, false;
    0x13 => HistoryReq(HistoryReq), HISTORY_REQ, pc, false;
    0x14 => HistoryResp(HistoryResp), HISTORY_RESP, pc, false;
    0x15 => ClipboardText(ClipboardText), CLIP_TEXT, pc, false;
    0x16 => ClipboardImage(ClipboardImage), CLIP_IMAGE, pc, false;
    // --- notifications ---------------------------------------------------------------------
    0x20 => NotifPost(NotifPost), NOTIF_POST, pc, false;
    0x21 => NotifRemoved(NotifRemoved), NOTIF_REMOVED, pc, false;
    0x22 => NotifAction(NotifAction), NOTIF_ACTION, pc, false;
    0x23 => NotifIcon(NotifIcon), NOTIF_ICON, pc, true;
    // --- calls -----------------------------------------------------------------------------
    0x30 => CallEvent(CallEvent), CALL_STATE, pc, false;
    0x31 => CallCommand(CallCommand), CALL_CMD, pc, false;
    0x32 => CallLogReq(CallLogReq), CALLLOG_REQ, pc, false;
    0x33 => CallLogResp(CallLogResp), CALLLOG_RESP, pc, false;
    0x34 => DialCommand(DialCommand), CALL_DIAL, pc, true;
    0x35 => ContactsReq(ContactsReq), CONTACTS_REQ, pc, true;
    0x36 => ContactsResp(ContactsResp), CONTACTS_RESP, pc, true;
    0x37 => CallAudioStatus(CallAudioStatus), CALL_AUDIO, pc, true;
    // --- sms -------------------------------------------------------------------------------
    0x40 => SmsThreadsReq(SmsThreadsReq), SMS_THREADS_REQ, pc, false;
    0x41 => SmsThreadsResp(SmsThreadsResp), SMS_THREADS_RESP, pc, false;
    0x42 => SmsMsgsReq(SmsMsgsReq), SMS_MSGS_REQ, pc, false;
    0x43 => SmsMsgsResp(SmsMsgsResp), SMS_MSGS_RESP, pc, false;
    0x44 => SmsSendCommand(SmsSendCommand), SMS_SEND, pc, false;
    0x45 => SmsEvent(SmsEvent), SMS_EVENT, pc, true;
    // --- hotspot ---------------------------------------------------------------------------
    0x50 => HotspotWakeCommand(HotspotWakeCommand), HOTSPOT_CMD, pc, false;
    0x51 => HotspotInfo(HotspotInfo), HOTSPOT_INFO, pc, false;
    // --- files & screen --------------------------------------------------------------------
    0x60 => FileOffer(FileOffer), FILE_OFFER, pc, false;
    0x61 => FileAccept(FileAccept), FILE_ACCEPT, pc, false;
    0x62 => FileChunk(Blob), FILE_DATA, raw, false;
    0x63 => FileDone(FileDone), FILE_DONE, pc, false;
    0x64 => ScreenControl(ScreenControl), SCREEN_CTL, pc, true;
    0x65 => ScreenFrame(ScreenFrame), SCREEN_FRAME, pc, true;
    0x66 => FsListReq(FsListReq), FS_LIST_REQ, pc, true;
    0x67 => FsListResp(FsListResp), FS_LIST_RESP, pc, true;
    0x68 => FsGet(FsGet), FS_GET, pc, true;
    0x69 => FsThumbReq(FsThumbReq), FS_THUMB_REQ, pc, true;
    0x6a => FsThumbResp(FsThumbResp), FS_THUMB_RESP, pc, true;
    // --- device / hub ----------------------------------------------------------------------
    0x70 => Ring(Ring), RING, pc, false;
    0x71 => Action(Action), ACTION, pc, true;
    0x72 => Status(Status), STATUS, pc, true;
}

impl Message {
    /// Scheduling class of this message.
    pub fn priority(&self) -> Priority {
        if Self::is_blob_type(self.msg_type()) || self.msg_type() == types::SCREEN_FRAME {
            Priority::Bulk
        } else {
            Priority::High
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_types_are_classified_by_optional_flag() {
        assert_eq!(
            Message::decode_payload(0xee, Flags::OPTIONAL, &[]),
            Err(ProtoError::UnknownType {
                ty: 0xee,
                optional: true
            })
        );
        assert_eq!(
            Message::decode_payload(0xee, Flags::empty(), &[]),
            Err(ProtoError::UnknownType {
                ty: 0xee,
                optional: false
            })
        );
    }

    #[test]
    fn optional_and_blob_classification() {
        assert!(Message::is_optional_type(types::STATUS));
        assert!(!Message::is_optional_type(types::HELLO));
        assert!(Message::is_blob_type(types::CLIP_DATA));
        assert!(Message::is_blob_type(types::FILE_DATA));
        assert!(!Message::is_blob_type(types::CLIP_IMAGE));
    }

    #[test]
    fn truncated_payloads_error_not_panic() {
        let m = Message::Ping(Ping { nonce: u64::MAX });
        let p = m.encode_payload().unwrap();
        for cut in 0..p.len() {
            assert!(Message::decode_payload(types::PING, Flags::empty(), &p[..cut]).is_err());
        }
    }
}
