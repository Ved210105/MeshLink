//! SMS bridge.

use serde::{Deserialize, Serialize};

use super::{PhoneNumber, ShortText, Text};
use crate::BVec;

/// `SMS_THREADS_REQ` (0x40).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreadsReq {
    pub offset: u32,
    pub limit: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThread {
    pub thread_id: u64,
    pub addresses: BVec<PhoneNumber, 8>,
    pub contact_name: Option<ShortText>,
    pub snippet: Text,
    pub last_unix_ms: u64,
    pub unread: u32,
}

/// `SMS_THREADS_RESP` (0x41).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreadsResp {
    pub threads: BVec<SmsThread, 50>,
    pub more: bool,
}

/// `SMS_MSGS_REQ` (0x42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMsgsReq {
    pub thread_id: u64,
    pub before_unix_ms: Option<u64>,
    pub limit: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessage {
    pub id: u64,
    pub thread_id: u64,
    pub address: PhoneNumber,
    pub body: Text,
    pub when_unix_ms: u64,
    pub outgoing: bool,
    pub read: bool,
}

/// `SMS_MSGS_RESP` (0x43).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMsgsResp {
    pub thread_id: u64,
    pub messages: BVec<SmsMessage, 100>,
    pub more: bool,
}

/// `SMS_SEND` (0x44): others → phone. Result is an `ACK`/`ERROR` with `ref_id = request_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsSendCommand {
    pub request_id: u32,
    pub thread_id: Option<u64>,
    pub address: PhoneNumber,
    pub body: Text,
    /// `None` = default SMS subscription.
    pub sim_slot: Option<u8>,
}

/// `SMS_EVENT` (0x45, OPTIONAL): phone → others, a newly received SMS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsEvent {
    pub message: SmsMessage,
    pub contact_name: Option<ShortText>,
}
