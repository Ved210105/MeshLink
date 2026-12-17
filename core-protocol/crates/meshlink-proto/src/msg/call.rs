//! Call bridge.

use serde::{Deserialize, Serialize};

use super::{ShortText, Text};
use crate::BVec;

/// Phone number / address (E.164 or display form).
pub type PhoneNumber = crate::BStr<64>;

open_enum! {
    pub enum CallState {
        Idle = 0,
        Ringing = 1,
        OffHook = 2,
        Missed = 3,
    }
}

/// `CALL_STATE` (0x30): phone → others.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallEvent {
    /// Phone-local id of the call (stable for its lifetime).
    pub call_id: u32,
    pub state: CallState,
    pub number: Option<PhoneNumber>,
    pub contact_name: Option<ShortText>,
    pub photo_sha256: Option<[u8; 32]>,
    pub sim_slot: u8,
    pub when_unix_ms: u64,
}

open_enum! {
    pub enum CallAction {
        Answer = 1,
        Decline = 2,
        Silence = 3,
        DeclineWithSms = 4,
        HangUp = 5,
        SpeakerOn = 6,
        SpeakerOff = 7,
        MuteOn = 8,
        MuteOff = 9,
        /// Ask the phone to prompt the user to turn Bluetooth on (needed for computer call audio).
        BluetoothOn = 10,
        /// The sender is bringing call audio over Bluetooth HFP: the phone must not force its
        /// speakerphone for a short grace period, and falls back to it only if no Bluetooth
        /// audio link opens.
        PreferBluetooth = 11,
    }
}

/// `CALL_CMD` (0x31): others → phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallCommand {
    pub call_id: u32,
    pub action: CallAction,
    /// Body for [`CallAction::DeclineWithSms`].
    pub sms_text: Option<Text>,
}

open_enum! {
    /// Where the phone is currently playing call audio.
    pub enum AudioRoute {
        /// No call audio (idle) or not reported.
        Idle = 0,
        Earpiece = 1,
        Speaker = 2,
        Bluetooth = 3,
        Wired = 4,
    }
}

/// `CALL_AUDIO` (0x37, OPTIONAL): phone → others. The phone's Bluetooth / call-audio readiness,
/// sent when it changes and when a peer connects. Computers use it to decide whether to bring
/// up Bluetooth hands-free at all and to know, by their own adapter address, whether they are
/// the device holding the HFP link or the voice (SCO) audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAudioStatus {
    /// Classic Bluetooth is switched on (not merely BLE scanning).
    pub bluetooth_on: bool,
    /// Uppercase `AA:BB:CC:DD:EE:FF` addresses with an HFP service-level connection to the phone.
    pub hfp_connected: BVec<ShortText, 4>,
    /// Address of the device currently carrying call voice audio (SCO/eSCO), if any.
    pub sco_device: Option<ShortText>,
    pub route: AudioRoute,
    /// A call is in progress on the phone.
    pub in_call: bool,
}

/// `CALLLOG_REQ` (0x32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogReq {
    pub before_unix_ms: Option<u64>,
    pub limit: u16,
}

open_enum! {
    pub enum CallLogKind {
        Incoming = 1,
        Outgoing = 2,
        Missed = 3,
        Rejected = 4,
        Blocked = 5,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogEntry {
    pub number: PhoneNumber,
    pub contact_name: Option<ShortText>,
    pub kind: CallLogKind,
    pub when_unix_ms: u64,
    pub duration_s: u32,
}

/// `CALLLOG_RESP` (0x33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogResp {
    pub entries: BVec<CallLogEntry, 50>,
    pub more: bool,
}

/// `CALL_DIAL` (0x34, optional): others → phone — place an outgoing cellular call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialCommand {
    pub number: PhoneNumber,
    pub sim_slot: Option<u8>,
}

/// `CONTACTS_REQ` (0x35, optional): others → phone — request a page of contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsReq {
    pub offset: u32,
    pub limit: u16,
}

/// One phone-book entry returned by [`ContactsResp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactEntry {
    pub name: ShortText,
    pub number: PhoneNumber,
    pub label: Option<ShortText>,
}

/// `CONTACTS_RESP` (0x36, optional): phone → requester — paged phone book (up to 200 per page).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsResp {
    pub offset: u32,
    pub contacts: BVec<ContactEntry, 200>,
    pub more: bool,
}
